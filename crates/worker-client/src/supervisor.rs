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
//!   run, so it never slows the cold start. After
//!   [`Config::max_boot_failures`] failed boots in a row the supervisor
//!   stops starting workers and answers every run [`Answer::Broken`].
//! - **Recycling.** MicroHs's REPL gets slower with every module it compiles
//!   (about 14 ms more per code edit, measured in Phase 2: 0.75 s rising to
//!   3.3 s after 128 edits, with or without cancels). So after
//!   [`Config::recycle_after`] compiles, the active worker is replaced at the
//!   next moment it is idle with nothing waiting, by the spare or a new
//!   worker. That costs a boot (while the user reads the result) and one cold
//!   compile, instead of an ever slower worker.
//! - **Stale messages.** A message from a worker that was replaced, or about
//!   a run that already has its answer, changes nothing.

use crate::protocol::{CrashKind, Engine, FromWorker, Outcome, RunId, RunOptions, ToWorker};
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
    /// Replace the active worker once it has compiled this many modules,
    /// at its next idle moment; `None` never does.
    pub recycle_after: Option<u32>,
}

impl Config {
    /// The decided defaults (`docs/phase2-plan.md`): a 32M heap, a 4M
    /// stack, no spare, soft cancel, a 5 s run timeout, a 3 s cancel grace,
    /// a 60 s boot timeout, and a new worker after 20 compiles.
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
            recycle_after: Some(20),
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
    },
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
    broken: Option<String>,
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
            broken: None,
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
        if let Some(reason) = &self.broken {
            out.push(Command::Finished { run: id, answer: Answer::Broken { reason: reason.clone() } });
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

    /// A message from a worker.
    pub fn message(&mut self, now: Millis, worker: WorkerId, msg: FromWorker) -> Vec<Command> {
        let mut out = Vec::new();
        let is_active = self.active.as_ref().is_some_and(|w| w.id == worker);
        let is_spare = self.spare.as_ref().is_some_and(|w| w.id == worker);
        if !is_active && !is_spare {
            return out;
        }
        match msg {
            FromWorker::Ready { .. } => {
                let w = if is_active { self.active.as_mut() } else { self.spare.as_mut() };
                if let Some(w) = w
                    && matches!(w.state, State::Booting { .. })
                {
                    w.state = State::Idle;
                    self.boot_failures = 0;
                }
                if is_active {
                    self.dispatch(now, &mut out);
                }
            }
            FromWorker::Compiled { run_id, ok } => {
                if is_active && self.in_flight() == Some(run_id) {
                    if let Some(w) = self.active.as_mut() {
                        w.compiles = w.compiles.saturating_add(1);
                    }
                    let cancelled = matches!(&self.active, Some(Worker { state: State::Busy(f), .. }) if f.cancel.is_some());
                    if !cancelled {
                        out.push(Command::Compiled { run: run_id, ok });
                    }
                }
            }
            FromWorker::Result { run_id, outcome, .. } => {
                if is_active
                    && let Some(Worker { state: State::Busy(f), .. }) = &self.active
                    && f.run == run_id
                {
                    let answer = match (f.cancel, outcome) {
                        (Some((CancelReason::User, _)), _) => Answer::Cancelled,
                        (Some((CancelReason::Superseded, _)), _) => Answer::Superseded,
                        (Some((CancelReason::Timeout, _)), _) => Answer::TimedOut,
                        (None, outcome) => Answer::Done { outcome },
                    };
                    out.push(Command::Finished { run: run_id, answer });
                    if let Some(w) = self.active.as_mut() {
                        w.state = State::Idle;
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
        }
    }

    // Replaces a worker that has compiled enough, if it is idle and no run
    // waits.
    fn maybe_recycle(&mut self, now: Millis, out: &mut Vec<Command>) {
        let Some(limit) = self.config.recycle_after else { return };
        let due = self.active.as_ref().is_some_and(|w| w.state == State::Idle && w.compiles >= limit);
        if due && self.waiting.is_none() && self.broken.is_none() {
            self.replace_active(now, out);
        }
    }

    fn maybe_spawn_spare(&mut self, now: Millis, out: &mut Vec<Command>) {
        if self.config.spare == Spare::Warm
            && self.spare.is_none()
            && self.active_answered
            && self.broken.is_none()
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
        let booting = |w: &Worker| matches!(w.state, State::Booting { .. });
        if self.spare.as_ref().is_some_and(|w| w.id == worker) {
            let sp = self.spare.take();
            out.push(Command::Terminate { worker });
            if sp.as_ref().is_some_and(booting) {
                self.boot_failed(reason, out);
            }
            // A new spare comes after the next answered run.
            return;
        }
        let Some(active) = &self.active else { return };
        if active.id != worker {
            return;
        }
        let was_booting = booting(active);
        if let State::Busy(f) = &active.state {
            let answer = match f.cancel {
                Some((CancelReason::User, _)) => Answer::Cancelled,
                Some((CancelReason::Superseded, _)) => Answer::Superseded,
                Some((CancelReason::Timeout, _)) => Answer::TimedOut,
                None => Answer::Crashed { kind: kind.unwrap_or(CrashKind::Load), reason: reason.clone() },
            };
            out.push(Command::Finished { run: f.run, answer });
        }
        if was_booting {
            self.boot_failed(reason, out);
            if self.broken.is_some() {
                if let Some(old) = self.active.take() {
                    out.push(Command::Terminate { worker: old.id });
                }
                return;
            }
        }
        self.replace_active(now, out);
        self.dispatch(now, out);
    }

    fn boot_failed(&mut self, reason: String, out: &mut Vec<Command>) {
        self.boot_failures += 1;
        if self.boot_failures >= self.config.max_boot_failures {
            let reason = format!(
                "the runtime failed to start {} times in a row; the last time: {reason}",
                self.boot_failures
            );
            if let Some((run, _)) = self.waiting.take() {
                out.push(Command::Finished { run, answer: Answer::Broken { reason: reason.clone() } });
            }
            if let Some(sp) = self.spare.take() {
                out.push(Command::Terminate { worker: sp.id });
            }
            self.broken = Some(reason);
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
