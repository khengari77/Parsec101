//! The supervisor: which worker runs what, and what happens when a run is
//! replaced, takes too long or kills its worker.
//!
//! A pure state machine, like `edit-timing`'s scheduler: no clock, timers or
//! I/O. The caller passes the current time to every call, carries out the
//! [`Command`]s it gets back (spawn a worker and post `init` to it, post a
//! message, terminate a worker, deliver an answer), sets one timer for
//! [`Supervisor::next_wakeup`], and reports what the workers send. The
//! browser shell (the `web` module) is that caller; the tests are another.
//!
//! The rules:
//!
//! - **Exactly one answer per run.** Every [`Supervisor::run`] ends in one
//!   [`Command::Finished`], whatever the workers do.
//! - **Latest wins.** One run is in flight at a time. A run requested while
//!   another waits replaces the waiting one, which is answered
//!   [`Answer::Superseded`]. What happens to the run in flight depends on
//!   [`Supersede`]: it is waited for, cancelled (Ctrl-C in the worker), or
//!   killed with its worker.
//! - **Timeouts.** A run gets [`Config::run_timeout`] from when it is sent to
//!   a booted worker. With [`Supersede::Cancel`] a timeout first cancels the
//!   run and keeps the worker if it answers within [`Config::cancel_grace`];
//!   otherwise, and with the other policies, the worker is terminated.
//! - **Replacing a worker.** After a crash, a kill or a boot that failed or
//!   took longer than [`Config::boot_timeout`], the active worker is
//!   replaced by the spare when there is one ([`Spare::Warm`]), or by a new
//!   worker. A spare is started only after the active worker has answered a
//!   run, so it never slows the cold start.
//! - **Failed boots.** A new active worker after a failed boot starts after a
//!   delay that grows with each failure in a row ([`Config::boot_backoff`],
//!   tripled each time). After [`Config::max_boot_failures`] failed boots in
//!   a row, or at once when the worker speaks another protocol (a stale
//!   bundle, which a retry can't fix), the supervisor stops starting workers
//!   and answers every run [`Answer::Broken`] until [`Supervisor::restart`].
//!   A worker that dies after `ready` but before its first run counts as a
//!   failed boot. A spare's failed boots are counted apart: after as many,
//!   no more spares are started, and the active worker carries on.
//! - **Recycling.** MicroHs's REPL gets slower with every module it compiles
//!   (about 14 ms more per code edit, measured in Phase 2: 0.75 s rising to
//!   3.3 s after 128 edits, with or without cancels). So after
//!   [`Config::recycle_after`] compiles, the active worker is replaced at the
//!   next moment it is idle with nothing waiting, by the spare or a new
//!   worker. That costs a boot (while the user reads the result) and one cold
//!   compile, instead of an ever slower worker. Each compile leaves about
//!   29,000 more live cells for every later GC to mark. A run that changes
//!   only the examples leaves nothing (11.02M reductions a run from the
//!   first to the 500th, once the worker stopped keeping the REPL's
//!   history), so [`Config::recycle_after_runs`] is only a backstop. A
//!   compile that a cancel caught still counts: the import runs to its end.
//! - **Stale messages.** A message from a worker that was replaced, or about
//!   a run that already has its answer, changes nothing.
//! - **A recycle never costs the working worker.** Its replacement boots
//!   first, as the spare, and takes over only once it is `ready`. The site's
//!   runtime files have hashed URLs, so a deploy deletes those of a page left
//!   open: if the replacement fails to load, the active worker carries on,
//!   recycling stops, and [`Command::ReplacementFailed`] says why. A crash or
//!   a kill still needs a new worker, and fails as a failed boot.

use crate::protocol::{CrashKind, Engine, EngineInfo, FromWorker, Outcome, RunId, RunOptions, ToWorker};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Milliseconds on the caller's clock.
pub type Millis = u64;

/// Identifies a worker. Increases by one for every worker started.
pub type WorkerId = u64;

/// What happens to the run in flight when a newer run is requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Supersede {
    /// Let it finish; the newer run waits.
    Wait,
    /// Cancel it with Ctrl-C and keep the worker; terminate it only if the
    /// cancel isn't answered within the grace.
    Cancel,
    /// Terminate its worker at once and run the newer one on another.
    Kill,
}

/// Whether a booted worker is kept in reserve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Spare {
    /// No spare: a replaced worker is replaced by a new one, which boots.
    None,
    /// One spare, booted and idle, takes over when the active worker goes.
    Warm,
}

/// The supervisor's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// MicroHs's heap, as `+RTS -H` takes it.
    pub heap: String,
    /// MicroHs's evaluation stack, as `+RTS -K` takes it.
    pub stack: Option<String>,
    /// What the workers load.
    pub engine: Engine,
    /// How long a run may take in a booted worker.
    pub run_timeout: Millis,
    /// How long a worker may take to boot.
    pub boot_timeout: Millis,
    /// How long a cancelled run may take to answer before its worker is
    /// terminated. A cancel waits for a compile in progress, so this covers
    /// one.
    pub cancel_grace: Millis,
    /// What a newer run does to the run in flight.
    pub supersede: Supersede,
    /// Whether to keep a spare worker.
    pub spare: Spare,
    /// Failed boots in a row before the supervisor gives up.
    pub max_boot_failures: u32,
    /// The delay before the first retry after a failed boot; each further
    /// failure in a row triples it.
    pub boot_backoff: Millis,
    /// Replace the active worker once it has compiled this many modules,
    /// at its next idle moment; `None` never does.
    pub recycle_after: Option<u32>,
    /// Replace the active worker once it has answered this many runs (each
    /// one counts, compiled or not, cancelled or not), at its next idle
    /// moment; `None` never does.
    pub recycle_after_runs: Option<u32>,
}

impl Config {
    /// The decided defaults (`docs/phase2-plan.md`): a 32M heap, a 4M
    /// stack, no spare, soft cancel, a 5 s run timeout, a 3 s cancel grace,
    /// a 60 s boot timeout, 3 boots (retried after 1 s, then 3 s), and a new
    /// worker after 20 compiles or 500 runs. A recycle costs a boot (3.2 to
    /// 4 s in Node on the dev PC) and a cold first run (3.5 s against 1.1 s);
    /// each compile makes later runs about 20 ms slower. The best period,
    /// sqrt(2 x cost / growth), is 15 to 24 compiles.
    #[must_use]
    pub fn new(engine: Engine) -> Self {
        Self {
            heap: "32M".into(),
            stack: Some("4M".into()),
            engine,
            run_timeout: 5_000,
            boot_timeout: 60_000,
            cancel_grace: 3_000,
            supersede: Supersede::Cancel,
            spare: Spare::None,
            max_boot_failures: 3,
            boot_backoff: 1_000,
            recycle_after: Some(20),
            recycle_after_runs: Some(500),
        }
    }
}

/// A run to do.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The user's module.
    pub source: String,
    /// The test strings.
    pub examples: Vec<String>,
    /// Options for the engine.
    pub options: RunOptions,
}

/// The one answer every run gets. As JSON (for the JavaScript API) it is an
/// object with `answer` set to the variant's name in kebab case; `done`
/// carries the worker's outcome under `outcome`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum Answer {
    /// The worker answered: the harness ran, or the module didn't compile,
    /// threw or was refused.
    Done {
        /// What the worker reported.
        outcome: Outcome,
        /// The worker's timings in milliseconds, by name (`write`,
        /// `compile`, `run`, `total`, as `docs/runtime-protocol.md` lists them).
        timings: serde_json::Map<String, serde_json::Value>,
    },
    /// Cancelled with [`Supervisor::cancel`].
    Cancelled,
    /// Replaced by a newer run, before or while it ran.
    Superseded,
    /// Took longer than the run timeout.
    TimedOut,
    /// Its worker died.
    #[serde(rename_all = "camelCase")]
    Crashed {
        /// Why.
        kind: CrashKind,
        /// What the runtime said.
        reason: String,
    },
    /// The runtime failed to start too many times in a row; no worker runs.
    Broken {
        /// The last failure.
        reason: String,
        /// What the last failure was, if the worker said (`None` for a boot
        /// timeout). [`CrashKind::Load`] or [`CrashKind::Protocol`] means the
        /// page names runtime files that are gone or from another deploy.
        kind: Option<CrashKind>,
    },
}

impl Answer {
    /// A timing from a [`Answer::Done`], in milliseconds.
    #[must_use]
    pub fn timing(&self, name: &str) -> Option<f64> {
        match self {
            Self::Done { timings, .. } => timings.get(name).and_then(serde_json::Value::as_f64),
            _ => None,
        }
    }
}

/// What a worker said when it booted (its `ready` message).
#[derive(Clone, Debug, PartialEq)]
pub struct ReadyInfo {
    /// How long it took to boot, in milliseconds.
    pub boot_ms: f64,
    /// The engine it loaded.
    pub engine: EngineInfo,
    /// Its heap.
    pub heap: String,
    /// Its stack, if set.
    pub stack: Option<String>,
    /// Its wasm memory after booting, in bytes.
    pub memory_bytes: u64,
}

/// What the caller must do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Create a worker with this id and post `init` to it.
    Spawn {
        /// The new worker.
        worker: WorkerId,
        /// The `init` message for it.
        init: ToWorker,
    },
    /// Post a message to a worker.
    Post {
        /// The worker.
        worker: WorkerId,
        /// The message.
        msg: ToWorker,
    },
    /// Terminate a worker. Nothing it sends afterwards matters.
    Terminate {
        /// The worker.
        worker: WorkerId,
    },
    /// The run's module compiled (`ok`) or didn't, before its answer.
    Compiled {
        /// The run.
        run: RunId,
        /// Whether it compiled.
        ok: bool,
        /// The worker already held the module and skipped the import.
        cached: bool,
    },
    /// A worker started to replace the active one failed to load, or spoke
    /// another protocol: most likely the site was redeployed and the files
    /// this page names are gone. The active worker carries on and is no
    /// longer recycled. Sent once.
    ReplacementFailed {
        /// What the replacement said.
        reason: String,
    },
    /// The run's one answer.
    Finished {
        /// The run.
        run: RunId,
        /// The answer.
        answer: Answer,
    },
}

/// Where the runtime stands, for the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// The active worker is booting.
    Booting,
    /// The active worker is idle.
    Idle,
    /// A run is in flight.
    Running,
    /// Too many failed boots; no worker runs.
    Broken,
}

/// Why a run in flight is being cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CancelReason {
    User,
    Superseded,
    Timeout,
}

#[derive(Clone, Debug, PartialEq)]
struct InFlight {
    run: RunId,
    /// When the run times out.
    deadline: Millis,
    /// Set once a cancel was sent: why, and when the worker is terminated
    /// if the run hasn't answered.
    cancel: Option<(CancelReason, Millis)>,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Booting { until: Millis },
    Idle,
    Busy(InFlight),
}

#[derive(Clone, Debug, PartialEq)]
struct Worker {
    id: WorkerId,
    state: State,
    /// Modules it has compiled (its `compiled` messages).
    compiles: u32,
    /// Runs it has answered.
    runs: u32,
    /// Whether a run was ever sent to it.
    used: bool,
    /// Its `ready` message, once booted.
    info: Option<ReadyInfo>,
}

/// The supervisor. See the module documentation.
#[derive(Debug)]
pub struct Supervisor {
    config: Config,
    next_run: RunId,
    next_worker: WorkerId,
    active: Option<Worker>,
    spare: Option<Worker>,
    /// The run waiting for the active worker, if any.
    waiting: Option<(RunId, Request)>,
    /// Runs that have an answer and are no longer tracked are simply absent;
    /// runs in the system are the waiting one and the one in flight.
    boot_failures: u32,
    /// The spare's failed boots in a row.
    spare_failures: u32,
    /// When to start a new active worker, after a failed boot; the active
    /// slot is empty until then.
    respawn_at: Option<Millis>,
    /// Why no worker runs, and the kind of the last failure.
    broken: Option<(String, Option<CrashKind>)>,
    /// A recycle's replacement failed to load: the active worker is kept
    /// for good.
    recycle_off: bool,
    /// Whether the active worker has answered a run since it booted (the
    /// spare is started only then).
    active_answered: bool,
}

impl Supervisor {
    /// Starts the supervisor and its first worker.
    #[must_use]
    pub fn new(config: Config, now: Millis) -> (Self, Vec<Command>) {
        let mut s = Self {
            config,
            next_run: 1,
            next_worker: 1,
            active: None,
            spare: None,
            waiting: None,
            boot_failures: 0,
            spare_failures: 0,
            respawn_at: None,
            broken: None,
            recycle_off: false,
            active_answered: false,
        };
        let mut out = Vec::new();
        let w = s.spawn(now, &mut out);
        s.active = Some(w);
        (s, out)
    }

    /// The settings.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Changes the settings that can change at run time: the timeouts, the
    /// grace, the supersede policy and the spare policy. The heap, stack and
    /// engine apply to workers started afterwards.
    pub fn set_config(&mut self, now: Millis, config: Config) -> Vec<Command> {
        self.config = config;
        let mut out = Vec::new();
        if self.config.spare == Spare::None
            && let Some(sp) = self.spare.take()
        {
            out.push(Command::Terminate { worker: sp.id });
        }
        self.maybe_spawn_spare(now, &mut out);
        out
    }

    /// Where the runtime stands.
    #[must_use]
    pub fn status(&self) -> Status {
        if self.broken.is_some() {
            return Status::Broken;
        }
        match self.active.as_ref().map(|w| &w.state) {
            Some(State::Booting { .. }) | None => Status::Booting,
            Some(State::Idle) => Status::Idle,
            Some(State::Busy(_)) => Status::Running,
        }
    }

    /// The ids of the workers that are alive: the active one, then the spare.
    #[must_use]
    pub fn workers(&self) -> Vec<WorkerId> {
        self.active.iter().chain(self.spare.iter()).map(|w| w.id).collect()
    }

    /// What the active worker said when it booted, once it has.
    #[must_use]
    pub fn ready_info(&self) -> Option<&ReadyInfo> {
        self.active.as_ref().and_then(|w| w.info.as_ref())
    }

    /// Starts over after [`Status::Broken`]: forgets the failed boots and
    /// starts a worker. Does nothing otherwise.
    pub fn restart(&mut self, now: Millis) -> Vec<Command> {
        let mut out = Vec::new();
        if self.broken.take().is_some() {
            self.boot_failures = 0;
            self.spare_failures = 0;
            self.respawn_at = None;
            if self.active.is_none() {
                let w = self.spawn(now, &mut out);
                self.active = Some(w);
            }
        }
        out
    }

    /// The run in flight, if any.
    #[must_use]
    pub fn in_flight(&self) -> Option<RunId> {
        match self.active.as_ref().map(|w| &w.state) {
            Some(State::Busy(f)) => Some(f.run),
            _ => None,
        }
    }

    /// Requests a run. Returns its id; its answer comes later as
    /// [`Command::Finished`].
    pub fn run(&mut self, now: Millis, req: Request) -> (RunId, Vec<Command>) {
        let id = self.next_run;
        self.next_run += 1;
        let mut out = Vec::new();
        if let Some((reason, kind)) = &self.broken {
            out.push(Command::Finished {
                run: id,
                answer: Answer::Broken { reason: reason.clone(), kind: *kind },
            });
            return (id, out);
        }
        if let Some((old, _)) = self.waiting.take() {
            out.push(Command::Finished { run: old, answer: Answer::Superseded });
        }
        self.waiting = Some((id, req));
        if let Some(Worker { state: State::Busy(f), .. }) = &self.active {
            match self.config.supersede {
                Supersede::Wait => {}
                Supersede::Cancel => {
                    if f.cancel.is_none() {
                        self.send_cancel(now, CancelReason::Superseded, &mut out);
                    }
                }
                Supersede::Kill => {
                    let run = f.run;
                    out.push(Command::Finished { run, answer: Answer::Superseded });
                    self.replace_active(now, &mut out);
                }
            }
        }
        self.dispatch(now, &mut out);
        (id, out)
    }

    /// Cancels a run: the waiting one at once, the one in flight by Ctrl-C
    /// (or by terminating its worker, with [`Supersede::Kill`]). A run that
    /// already has its answer is ignored.
    pub fn cancel(&mut self, now: Millis, run: RunId) -> Vec<Command> {
        let mut out = Vec::new();
        if self.waiting.as_ref().is_some_and(|(id, _)| *id == run) {
            self.waiting = None;
            out.push(Command::Finished { run, answer: Answer::Cancelled });
            return out;
        }
        if let Some(Worker { state: State::Busy(f), .. }) = &self.active
            && f.run == run
            && f.cancel.is_none()
        {
            if self.config.supersede == Supersede::Kill {
                out.push(Command::Finished { run, answer: Answer::Cancelled });
                self.replace_active(now, &mut out);
                self.dispatch(now, &mut out);
            } else {
                self.send_cancel(now, CancelReason::User, &mut out);
            }
        }
        out
    }

    /// Ends a run by terminating its worker at once, whatever the supersede
    /// policy: for a run that Ctrl-C wouldn't stop soon, such as one still
    /// compiling (the worker sends Ctrl-C only to the user's code). A waiting
    /// run is dropped as by [`cancel`](Self::cancel). The answer is
    /// `Cancelled`, or that of a cancel already sent for the run. A run that
    /// already has its answer is ignored.
    pub fn terminate(&mut self, now: Millis, run: RunId) -> Vec<Command> {
        let mut out = Vec::new();
        if self.waiting.as_ref().is_some_and(|(id, _)| *id == run) {
            self.waiting = None;
            out.push(Command::Finished { run, answer: Answer::Cancelled });
            return out;
        }
        if let Some(Worker { state: State::Busy(f), .. }) = &self.active
            && f.run == run
        {
            let answer = match f.cancel {
                Some((CancelReason::Superseded, _)) => Answer::Superseded,
                Some((CancelReason::Timeout, _)) => Answer::TimedOut,
                Some((CancelReason::User, _)) | None => Answer::Cancelled,
            };
            out.push(Command::Finished { run, answer });
            self.replace_active(now, &mut out);
            self.dispatch(now, &mut out);
        }
        out
    }

    /// A message from a worker.
    pub fn message(&mut self, now: Millis, worker: WorkerId, msg: FromWorker) -> Vec<Command> {
        let mut out = Vec::new();
        let is_active = self.active.as_ref().is_some_and(|w| w.id == worker);
        let is_spare = self.spare.as_ref().is_some_and(|w| w.id == worker);
        if !is_active && !is_spare {
            return out;
        }
        match msg {
            FromWorker::Ready { boot_ms, engine, heap, stack, memory_bytes } => {
                let w = if is_active { self.active.as_mut() } else { self.spare.as_mut() };
                if let Some(w) = w
                    && matches!(w.state, State::Booting { .. })
                {
                    w.state = State::Idle;
                    w.info = Some(ReadyInfo { boot_ms, engine, heap, stack, memory_bytes });
                    // The active worker's failed boots are forgotten at its
                    // first run (`dispatch`), since one that dies before it
                    // still counts as a failed boot.
                    if is_spare {
                        self.spare_failures = 0;
                    }
                }
                if is_active {
                    self.dispatch(now, &mut out);
                } else {
                    self.maybe_recycle(now, &mut out);
                }
            }
            FromWorker::Compiled { run_id, ok, cached } => {
                if is_active && self.in_flight() == Some(run_id) {
                    if let Some(w) = self.active.as_mut().filter(|_| !cached) {
                        w.compiles = w.compiles.saturating_add(1);
                    }
                    // Passed on also when a cancel is pending: the worker
                    // keeps a module it compiled through a cancel, and the
                    // scheduler must know it has it.
                    out.push(Command::Compiled { run: run_id, ok, cached });
                }
            }
            FromWorker::Result { run_id, outcome, timings } => {
                if is_active
                    && let Some(Worker { state: State::Busy(f), .. }) = &self.active
                    && f.run == run_id
                {
                    let answer = match (f.cancel, outcome) {
                        // A compile that failed while a user or timeout cancel
                        // was on its way still answers with its errors: the
                        // worker has already sent compiled(false), so the
                        // client has no reason to run it again, and an answer
                        // of Cancelled or TimedOut would lose the only copy of
                        // the diagnostics. A superseded run's errors are for
                        // source the user has already changed.
                        (
                            Some((CancelReason::User | CancelReason::Timeout, _)),
                            outcome @ Outcome::Compile { .. },
                        ) => Answer::Done { outcome, timings },
                        (Some((CancelReason::User, _)), _) => Answer::Cancelled,
                        (Some((CancelReason::Superseded, _)), _) => Answer::Superseded,
                        (Some((CancelReason::Timeout, _)), _) => Answer::TimedOut,
                        (None, outcome) => Answer::Done { outcome, timings },
                    };
                    out.push(Command::Finished { run: run_id, answer });
                    if let Some(w) = self.active.as_mut() {
                        w.state = State::Idle;
                        w.runs = w.runs.saturating_add(1);
                    }
                    self.active_answered = true;
                    self.maybe_spawn_spare(now, &mut out);
                    self.dispatch(now, &mut out);
                    self.maybe_recycle(now, &mut out);
                }
            }
            FromWorker::Crash { kind, reason } => self.died(now, worker, Some(kind), reason, &mut out),
        }
        out
    }

    /// A worker failed in a way it couldn't report: its script didn't load,
    /// it threw, or it sent a message this side can't read (another protocol
    /// version, or garbage).
    pub fn worker_error(
        &mut self,
        now: Millis,
        worker: WorkerId,
        kind: CrashKind,
        reason: String,
    ) -> Vec<Command> {
        let mut out = Vec::new();
        self.died(now, worker, Some(kind), reason, &mut out);
        out
    }

    /// The timer set for [`Self::next_wakeup`] fired (or any time: calling
    /// it early does nothing).
    pub fn tick(&mut self, now: Millis) -> Vec<Command> {
        let mut out = Vec::new();
        if let Some(sp) = &self.spare
            && let State::Booting { until } = sp.state
            && now >= until
        {
            let id = sp.id;
            self.died(
                now,
                id,
                None,
                format!("the worker did not start in {} ms", self.config.boot_timeout),
                &mut out,
            );
        }
        if let Some(at) = self.respawn_at
            && now >= at
        {
            self.respawn_at = None;
            let w = self.spawn(now, &mut out);
            self.active = Some(w);
            return out;
        }
        let Some(active) = &self.active else { return out };
        match &active.state {
            State::Booting { until } if now >= *until => {
                let id = active.id;
                self.died(
                    now,
                    id,
                    None,
                    format!("the worker did not start in {} ms", self.config.boot_timeout),
                    &mut out,
                );
            }
            State::Busy(f) => {
                let f = f.clone();
                match f.cancel {
                    Some((why, kill_at)) if now >= kill_at => {
                        let answer = match why {
                            CancelReason::User => Answer::Cancelled,
                            CancelReason::Superseded => Answer::Superseded,
                            CancelReason::Timeout => Answer::TimedOut,
                        };
                        out.push(Command::Finished { run: f.run, answer });
                        self.replace_active(now, &mut out);
                        self.dispatch(now, &mut out);
                    }
                    None if now >= f.deadline => {
                        if self.config.supersede == Supersede::Cancel {
                            self.send_cancel(now, CancelReason::Timeout, &mut out);
                        } else {
                            out.push(Command::Finished { run: f.run, answer: Answer::TimedOut });
                            self.replace_active(now, &mut out);
                            self.dispatch(now, &mut out);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        out
    }

    /// When [`Self::tick`] must be called next, if ever.
    #[must_use]
    pub fn next_wakeup(&self) -> Option<Millis> {
        let mut at: Option<Millis> = None;
        let mut consider = |t: Millis| at = Some(at.map_or(t, |a| a.min(t)));
        if let Some(t) = self.respawn_at {
            consider(t);
        }
        for w in self.active.iter().chain(self.spare.iter()) {
            match &w.state {
                State::Booting { until } => consider(*until),
                State::Busy(f) => consider(f.cancel.map_or(f.deadline, |(_, kill_at)| kill_at)),
                State::Idle => {}
            }
        }
        at
    }

    // A new worker, booting.
    fn spawn(&mut self, now: Millis, out: &mut Vec<Command>) -> Worker {
        let id = self.next_worker;
        self.next_worker += 1;
        out.push(Command::Spawn {
            worker: id,
            init: ToWorker::Init {
                heap: self.config.heap.clone(),
                stack: self.config.stack.clone(),
                engine: self.config.engine.clone(),
            },
        });
        Worker {
            id,
            state: State::Booting { until: now.saturating_add(self.config.boot_timeout) },
            compiles: 0,
            runs: 0,
            used: false,
            info: None,
        }
    }

    // Replaces a worker that has compiled or run enough, if it is idle and
    // no run waits, by a spare that has booted; starts one if there is none.
    fn maybe_recycle(&mut self, now: Millis, out: &mut Vec<Command>) {
        let reached = |limit: Option<u32>, n: u32| limit.is_some_and(|l| n >= l);
        let due = self.active.as_ref().is_some_and(|w| {
            w.state == State::Idle
                && (reached(self.config.recycle_after, w.compiles)
                    || reached(self.config.recycle_after_runs, w.runs))
        });
        if !due || self.waiting.is_some() || self.broken.is_some() || self.recycle_off {
            return;
        }
        match &self.spare {
            Some(sp) if sp.state == State::Idle => self.replace_active(now, out),
            // Takes over when it is ready.
            Some(_) => {}
            None if self.spare_failures < self.config.max_boot_failures => {
                let w = self.spawn(now, out);
                self.spare = Some(w);
            }
            None => {}
        }
    }

    fn maybe_spawn_spare(&mut self, now: Millis, out: &mut Vec<Command>) {
        if self.config.spare == Spare::Warm
            && self.spare.is_none()
            && self.active_answered
            && self.broken.is_none()
            && self.spare_failures < self.config.max_boot_failures
        {
            let w = self.spawn(now, out);
            self.spare = Some(w);
        }
    }

    // Sends the waiting run to the active worker if it is idle.
    fn dispatch(&mut self, now: Millis, out: &mut Vec<Command>) {
        let Some(active) = self.active.as_mut() else { return };
        if active.state != State::Idle {
            return;
        }
        let Some((run, req)) = self.waiting.take() else { return };
        active.used = true;
        self.boot_failures = 0;
        active.state = State::Busy(InFlight {
            run,
            deadline: now.saturating_add(self.config.run_timeout),
            cancel: None,
        });
        out.push(Command::Post {
            worker: active.id,
            msg: ToWorker::Run {
                run_id: run,
                source: req.source,
                examples: req.examples,
                options: req.options,
            },
        });
    }

    fn send_cancel(&mut self, now: Millis, why: CancelReason, out: &mut Vec<Command>) {
        let grace = self.config.cancel_grace;
        if let Some(Worker { id, state: State::Busy(f), .. }) = self.active.as_mut() {
            f.cancel = Some((why, now.saturating_add(grace)));
            out.push(Command::Post { worker: *id, msg: ToWorker::Cancel { run_id: f.run } });
        }
    }

    // Terminates the active worker and puts the spare, or a new worker, in
    // its place. The run in flight, if any, must already have its answer.
    fn replace_active(&mut self, now: Millis, out: &mut Vec<Command>) {
        if let Some(old) = self.active.take() {
            out.push(Command::Terminate { worker: old.id });
        }
        self.active_answered = false;
        self.active = Some(match self.spare.take() {
            Some(sp) => sp,
            None => self.spawn(now, out),
        });
    }

    // A worker died: crashed, failed to load or boot, or spoke another
    // protocol. `kind` is None for a boot timeout.
    fn died(
        &mut self,
        now: Millis,
        worker: WorkerId,
        kind: Option<CrashKind>,
        reason: String,
        out: &mut Vec<Command>,
    ) {
        // Booting, or booted and never given a run: either way it never
        // worked, which a retry may not fix.
        let failed_boot = |w: &Worker| matches!(w.state, State::Booting { .. }) || !w.used;
        // Another protocol (or garbage) from a booting worker means a stale
        // or broken bundle: the same script would say the same again.
        let fatal = kind == Some(CrashKind::Protocol);
        if self.spare.as_ref().is_some_and(|w| w.id == worker) {
            let sp = self.spare.take();
            out.push(Command::Terminate { worker });
            if sp.as_ref().is_some_and(failed_boot) {
                self.spare_failures = self.spare_failures.saturating_add(1);
                if fatal {
                    self.spare_failures = self.config.max_boot_failures;
                }
                // The files it was given are gone or from another deploy;
                // a recycle would only swap a working worker for that.
                if matches!(kind, Some(CrashKind::Load | CrashKind::Protocol)) && !self.recycle_off {
                    self.recycle_off = true;
                    out.push(Command::ReplacementFailed { reason });
                }
            }
            // A new spare comes after the next answered run.
            return;
        }
        let Some(active) = &self.active else { return };
        if active.id != worker {
            return;
        }
        let was_failed_boot = failed_boot(active);
        if let State::Busy(f) = &active.state {
            let answer = match f.cancel {
                Some((CancelReason::User, _)) => Answer::Cancelled,
                Some((CancelReason::Superseded, _)) => Answer::Superseded,
                Some((CancelReason::Timeout, _)) => Answer::TimedOut,
                None => Answer::Crashed { kind: kind.unwrap_or(CrashKind::Load), reason: reason.clone() },
            };
            out.push(Command::Finished { run: f.run, answer });
        }
        if !was_failed_boot {
            self.replace_active(now, out);
            self.dispatch(now, out);
            return;
        }
        if let Some(old) = self.active.take() {
            out.push(Command::Terminate { worker: old.id });
        }
        self.active_answered = false;
        self.boot_failed(fatal, kind, reason, out);
        if self.broken.is_some() {
            return;
        }
        // A booted spare takes over at once; otherwise a new worker starts
        // after the backoff.
        if let Some(sp) = self.spare.take() {
            self.active = Some(sp);
            self.dispatch(now, out);
        } else {
            let exp = self.boot_failures.saturating_sub(1).min(10);
            let delay = self.config.boot_backoff.saturating_mul(3_u64.saturating_pow(exp));
            self.respawn_at = Some(now.saturating_add(delay));
        }
    }

    fn boot_failed(&mut self, fatal: bool, kind: Option<CrashKind>, reason: String, out: &mut Vec<Command>) {
        self.boot_failures = self.boot_failures.saturating_add(1);
        if fatal || self.boot_failures >= self.config.max_boot_failures {
            let reason = if fatal {
                format!("the runtime can't be used: {reason}")
            } else {
                format!(
                    "the runtime failed to start {} times in a row; the last time: {reason}",
                    self.boot_failures
                )
            };
            if let Some((run, _)) = self.waiting.take() {
                out.push(Command::Finished { run, answer: Answer::Broken { reason: reason.clone(), kind } });
            }
            if let Some(sp) = self.spare.take() {
                out.push(Command::Terminate { worker: sp.id });
            }
            self.respawn_at = None;
            self.broken = Some((reason, kind));
        }
    }
}

/// The run ids in a list of commands that are answers, in order. A helper
/// for callers and tests.
#[must_use]
pub fn answers(out: &[Command]) -> BTreeMap<RunId, Answer> {
    out.iter()
        .filter_map(|c| match c {
            Command::Finished { run, answer } => Some((*run, answer.clone())),
            _ => None,
        })
        .collect()
}
