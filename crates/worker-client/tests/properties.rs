//! QuickCheck simulation of the supervisor.
//!
//! Each case is a random session: runs requested and cancelled at random
//! times, settings changed midway, and simulated workers that boot slowly,
//! fail to load, never boot, answer, compile, loop (answering a cancel or
//! not), crash, and keep talking after they were terminated, plus duplicate
//! and stray messages. The simulation carries out the supervisor's commands
//! as the browser shell would and checks every step against its own record
//! of what the workers are doing: every answer has a cause (a user cancel, a
//! newer run, an expired deadline, a broken runtime, or the worker's own
//! outcome), runs go only to the active worker, and no timer is ever owed
//! (a tick at any moment after the requested wakeups does nothing). Broken
//! sessions are restarted now and then, so they don't go vacuous. At the end
//! it lets every worker behave and checks that every run got its answer.
//!
//! Set P101_QC_SCALE to multiply the case count, P101_QC_SEED to replay a
//! seed, or QUICKCHECK_TESTS to run a fixed number of cases.

use quickcheck::{Arbitrary, Gen, QuickCheck, TestResult};
use std::collections::{BTreeMap, BTreeSet};
use worker_client::protocol::{
    CrashKind, Engine, EngineInfo, FromWorker, Outcome, RunId, RunOptions, ToWorker,
};
use worker_client::supervisor::{
    Answer, Command, Config, Millis, Request, Spare, Supersede, Supervisor, WorkerId,
};

fn tests(default: u64) -> u64 {
    let env = |name: &str| std::env::var(name).ok().and_then(|s| s.parse::<u64>().ok());
    env("QUICKCHECK_TESTS").unwrap_or_else(|| default * env("P101_QC_SCALE").unwrap_or(1).max(1))
}

/// Seeded from `P101_QC_SEED` when set, otherwise at random; the seed is
/// printed. `max_tests` is raised with `tests`: quickcheck fixes it at 10,000
/// otherwise, which would silently cap a larger count.
fn qc(size: usize, tests: u64) -> QuickCheck {
    use std::hash::{BuildHasher, RandomState};
    let seed = std::env::var("P101_QC_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| RandomState::new().hash_one(0u8));
    eprintln!("P101_QC_SEED={seed}");
    QuickCheck::new()
        .rng(Gen::from_size_and_seed(size, seed))
        .tests(tests)
        .max_tests(tests.saturating_mul(10))
}

/// A session: its length and the seed of everything random in it. Shrinking
/// shortens the session and keeps the seed.
#[derive(Clone, Debug)]
struct Session {
    seed: u64,
    steps: usize,
    supersede: Supersede,
    spare: Spare,
}

impl Arbitrary for Session {
    fn arbitrary(g: &mut Gen) -> Self {
        let supersede = *g.choose(&[Supersede::Wait, Supersede::Cancel, Supersede::Kill]).expect("non-empty");
        let spare = *g.choose(&[Spare::None, Spare::Warm]).expect("non-empty");
        Self { seed: u64::arbitrary(g), steps: usize::arbitrary(g) % 120 + 1, supersede, spare }
    }

    fn shrink(&self) -> Box<dyn Iterator<Item = Self>> {
        let me = self.clone();
        Box::new(self.steps.shrink().filter(|n| *n > 0).map(move |steps| Self { steps, ..me.clone() }))
    }
}

/// xorshift64*, so a session replays from its seed.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

#[derive(Clone, Debug)]
enum Event {
    Msg(WorkerId, FromWorker),
    Error(WorkerId, CrashKind),
}

#[derive(Debug, Default)]
struct SimWorker {
    /// Not terminated yet. A crashed worker stays alive as an object until
    /// the supervisor terminates it, but sends nothing more.
    alive: bool,
    crashed: bool,
    ready: bool,
    /// The run it is doing, and whether a cancel stops it.
    running: Option<(RunId, bool)>,
}

struct Sim {
    s: Supervisor,
    rng: Rng,
    now: Millis,
    /// Whether workers misbehave (false in the final drain).
    wild: bool,
    workers: BTreeMap<WorkerId, SimWorker>,
    events: BTreeMap<(Millis, u64), Event>,
    seq: u64,
    requested: BTreeSet<RunId>,
    answered: BTreeMap<RunId, Answer>,
    /// What each run's worker said it ended with, for checking Done answers.
    sent_outcome: BTreeMap<RunId, Outcome>,
    spare_policy: Spare,
    /// Whether workers are recycled: a recycle boots its replacement before
    /// it terminates the old worker, so two can be alive without a spare.
    recycles: bool,
    /// Whether a ReplacementFailed was sent (at most once).
    replacement_failed: bool,
    /// Runs the test cancelled.
    user_cancelled: BTreeSet<RunId>,
    /// When each run times out, from when it was sent and the run timeout
    /// then.
    deadline: BTreeMap<RunId, Millis>,
    run_timeout: Millis,
}

type Check = Result<(), String>;

impl Sim {
    fn schedule(&mut self, at: Millis, e: Event) {
        self.seq += 1;
        self.events.insert((at, self.seq), e);
    }

    fn apply(&mut self, out: Vec<Command>) -> Check {
        for c in out {
            match c {
                Command::Spawn { worker, init } => {
                    if self.workers.contains_key(&worker) {
                        return Err(format!("worker {worker} spawned twice"));
                    }
                    if !matches!(init, ToWorker::Init { .. }) {
                        return Err("spawn without init".into());
                    }
                    self.workers.insert(worker, SimWorker { alive: true, ..SimWorker::default() });
                    let at = self.now + 100 + self.rng.below(2_000);
                    let r = self.rng.below(100);
                    if !self.wild || r < 85 {
                        self.schedule(at, Event::Msg(worker, ready()));
                    } else if r < 95 {
                        self.schedule(at, Event::Error(worker, CrashKind::Load));
                    } else if r < 96 {
                        self.schedule(
                            at,
                            Event::Msg(
                                worker,
                                FromWorker::Crash { kind: CrashKind::Protocol, reason: "v2".into() },
                            ),
                        );
                    } // else: never boots
                }
                Command::Post { worker, msg } => {
                    let w =
                        self.workers.get_mut(&worker).ok_or(format!("post to unknown worker {worker}"))?;
                    if !w.alive || w.crashed {
                        return Err(format!("post to a terminated or crashed worker {worker}: {msg:?}"));
                    }
                    match msg {
                        ToWorker::Run { run_id, .. } => {
                            if !w.ready {
                                return Err(format!("run {run_id} sent to worker {worker} before it booted"));
                            }
                            if let Some((r, _)) = w.running {
                                return Err(format!(
                                    "run {run_id} sent to worker {worker} while it runs {r}"
                                ));
                            }
                            if self.answered.contains_key(&run_id) {
                                return Err(format!("run {run_id} sent after its answer"));
                            }
                            if self.s.workers().first() != Some(&worker) {
                                return Err(format!(
                                    "run {run_id} sent to worker {worker}, not the active one ({:?})",
                                    self.s.workers()
                                ));
                            }
                            self.deadline.insert(run_id, self.now + self.run_timeout);
                            let plan = if self.wild { self.rng.below(100) } else { 0 };
                            let cancellable = plan < 90;
                            w.running = Some((run_id, cancellable));
                            let t = self.now + 50 + self.rng.below(2_500);
                            if plan < 60 {
                                if self.rng.chance(70) {
                                    let ok = self.rng.chance(80);
                                    let cached = ok && self.rng.chance(30);
                                    self.schedule(
                                        t / 2 + self.now / 2,
                                        Event::Msg(worker, FromWorker::Compiled { run_id, ok, cached }),
                                    );
                                }
                                let outcome = if self.rng.chance(80) {
                                    Outcome::Run { json: format!("{{\"run\":{run_id}}}") }
                                } else {
                                    Outcome::Compile { diagnostics: vec![], output: vec![] }
                                };
                                self.schedule(t, Event::Msg(worker, result(run_id, outcome)));
                            } else if plan < 75 {
                                // A loop: only a cancel or a kill ends it.
                            } else if plan < 90 {
                                self.schedule(
                                    t,
                                    Event::Msg(
                                        worker,
                                        FromWorker::Crash { kind: CrashKind::Stack, reason: "deep".into() },
                                    ),
                                );
                            } // else: a loop that ignores cancels
                        }
                        ToWorker::Cancel { run_id } => match w.running {
                            Some((r, cancellable)) if r == run_id => {
                                if cancellable {
                                    let at = self.now + self.rng.below(1_200);
                                    self.schedule(at, Event::Msg(worker, result(run_id, Outcome::Cancelled)));
                                }
                            }
                            _ => {
                                return Err(format!(
                                    "cancel of {run_id} sent to worker {worker}, which runs {:?}",
                                    w.running
                                ));
                            }
                        },
                        ToWorker::Init { .. } => return Err("init posted outside a spawn".into()),
                    }
                }
                Command::Terminate { worker } => {
                    let w = self
                        .workers
                        .get_mut(&worker)
                        .ok_or(format!("terminate of unknown worker {worker}"))?;
                    if !w.alive {
                        return Err(format!("worker {worker} terminated twice"));
                    }
                    w.alive = false;
                }
                Command::Compiled { run, .. } => {
                    if self.answered.contains_key(&run) {
                        return Err(format!("compiled for {run} after its answer"));
                    }
                    let running =
                        self.workers.values().any(|w| w.alive && w.running.map(|(r, _)| r) == Some(run));
                    if !running {
                        return Err(format!("compiled for {run}, which no live worker runs"));
                    }
                }
                Command::ReplacementFailed { .. } => {
                    if self.replacement_failed {
                        return Err("ReplacementFailed sent twice".into());
                    }
                    self.replacement_failed = true;
                }
                Command::Finished { run, answer } => {
                    if !self.requested.contains(&run) {
                        return Err(format!("answer for unknown run {run}"));
                    }
                    if let Some(old) = self.answered.get(&run) {
                        return Err(format!("run {run} answered twice: {old:?} then {answer:?}"));
                    }
                    if let Answer::Done { outcome: o, .. } = &answer
                        && self.sent_outcome.get(&run) != Some(o)
                    {
                        return Err(format!(
                            "run {run} answered {o:?}, but its worker sent {:?}",
                            self.sent_outcome.get(&run)
                        ));
                    }
                    self.check_cause(run, &answer)?;
                    self.answered.insert(run, answer);
                }
            }
        }
        let alive = self.workers.values().filter(|w| w.alive).count();
        let limit = if self.spare_policy == Spare::Warm || self.recycles { 2 } else { 1 };
        if alive > limit {
            return Err(format!("{alive} workers alive, limit {limit}"));
        }
        if self.s.workers().len() != alive {
            return Err(format!("supervisor thinks {:?} are alive, {alive} are", self.s.workers()));
        }
        Ok(())
    }

    /// Every answer but Done needs a cause.
    fn check_cause(&self, run: RunId, answer: &Answer) -> Check {
        let ok = match answer {
            Answer::Done { .. } | Answer::Crashed { .. } => true,
            Answer::Cancelled => self.user_cancelled.contains(&run),
            Answer::Superseded => self.requested.iter().next_back().is_some_and(|last| *last > run),
            Answer::TimedOut => self.deadline.get(&run).is_some_and(|d| self.now >= *d),
            Answer::Broken { .. } => self.s.status() == worker_client::supervisor::Status::Broken,
        };
        if ok {
            Ok(())
        } else {
            Err(format!("run {run} answered {answer:?} at {} without a cause", self.now))
        }
    }

    /// Delivers the next due event, if any is due by `until`.
    fn deliver(&mut self, until: Millis) -> Result<bool, String> {
        let Some((&(at, seq), _)) = self.events.iter().next() else { return Ok(false) };
        if at > until {
            return Ok(false);
        }
        let e = self.events.remove(&(at, seq)).expect("present");
        self.now = self.now.max(at);
        let (worker, alive) = match &e {
            Event::Msg(w, _) | Event::Error(w, _) => (*w, self.workers.get(w).is_some_and(|x| x.alive)),
        };
        // A crashed worker sends nothing more.
        if self.workers.get(&worker).is_some_and(|x| x.crashed) {
            return Ok(true);
        }
        // A terminated worker's messages are mostly lost; sometimes one
        // still arrives, which must change nothing.
        if !alive && !self.rng.chance(20) {
            return Ok(true);
        }
        let out = match e {
            Event::Msg(w, msg) => {
                if alive {
                    let sw = self.workers.get_mut(&w).expect("worker");
                    match &msg {
                        FromWorker::Ready { .. } => sw.ready = true,
                        FromWorker::Result { run_id, outcome, .. } => {
                            if sw.running.map(|(r, _)| r) == Some(*run_id) {
                                sw.running = None;
                                self.sent_outcome.insert(*run_id, outcome.clone());
                            }
                        }
                        FromWorker::Crash { .. } => sw.crashed = true,
                        FromWorker::Compiled { .. } => {}
                    }
                }
                let out = self.s.message(self.now, w, msg);
                if !alive && !out.is_empty() {
                    return Err(format!("a message from terminated worker {worker} did something: {out:?}"));
                }
                out
            }
            Event::Error(w, kind) => {
                if let Some(sw) = self.workers.get_mut(&w) {
                    sw.crashed = true;
                }
                let out = self.s.worker_error(self.now, w, kind, "failed".into());
                if !alive && !out.is_empty() {
                    return Err(format!("an error from terminated worker {worker} did something: {out:?}"));
                }
                out
            }
        };
        // A worker that crashed is gone for the simulation too, whether or
        // not the supervisor terminates it.
        self.apply(out)?;
        Ok(true)
    }

    fn advance(&mut self, to: Millis) -> Check {
        loop {
            let wake = self.s.next_wakeup().filter(|w| *w <= to);
            let next_event = self.events.keys().next().map(|k| k.0).filter(|t| *t <= to);
            match (wake, next_event) {
                (Some(w), e) if e.is_none_or(|e| w <= e) => {
                    self.now = self.now.max(w);
                    let out = self.s.tick(self.now);
                    // A wakeup that is due must change something, or the
                    // caller's timer would fire forever.
                    if out.is_empty() && self.s.next_wakeup().is_some_and(|n| n <= self.now) {
                        return Err(format!("the wakeup at {w} did nothing and is still due"));
                    }
                    self.apply(out)?;
                }
                (_, Some(_)) => {
                    self.deliver(to)?;
                }
                _ => break,
            }
        }
        // Every due wakeup was handled: a tick now must find nothing to do,
        // or the supervisor failed to ask for a wakeup it needed.
        self.now = self.now.max(to);
        let out = self.s.tick(self.now);
        if !out.is_empty() {
            return Err(format!("a tick at {} did something no wakeup asked for: {out:?}", self.now));
        }
        Ok(())
    }
}

fn engine() -> Engine {
    Engine { id: "sim".into(), build_url: "b/".into(), harness_url: "h.hs".into(), harness_version: 1 }
}

fn ready() -> FromWorker {
    FromWorker::Ready {
        boot_ms: 1.0,
        engine: EngineInfo { id: "sim".into(), harness_version: 1 },
        heap: "32M".into(),
        stack: None,
        memory_bytes: 0,
    }
}

fn result(run_id: RunId, outcome: Outcome) -> FromWorker {
    FromWorker::Result { run_id, outcome, timings: serde_json::Map::new() }
}

fn simulate(session: &Session) -> Check {
    let recycle_after = if session.seed.is_multiple_of(3) {
        None
    } else {
        Some(u32::try_from(session.seed % 5).expect("small") + 1)
    };
    let recycle_after_runs = if session.seed.is_multiple_of(2) {
        None
    } else {
        Some(u32::try_from(session.seed % 7).expect("small") + 2)
    };
    let mut config = Config {
        supersede: session.supersede,
        spare: session.spare,
        recycle_after,
        recycle_after_runs,
        ..Config::new(engine())
    };
    let (s, out) = Supervisor::new(config.clone(), 0);
    let mut sim = Sim {
        s,
        rng: Rng(session.seed | 1),
        now: 0,
        wild: true,
        workers: BTreeMap::new(),
        events: BTreeMap::new(),
        seq: 0,
        requested: BTreeSet::new(),
        answered: BTreeMap::new(),
        sent_outcome: BTreeMap::new(),
        spare_policy: session.spare,
        recycles: recycle_after.is_some() || recycle_after_runs.is_some(),
        replacement_failed: false,
        user_cancelled: BTreeSet::new(),
        deadline: BTreeMap::new(),
        run_timeout: config.run_timeout,
    };
    sim.apply(out)?;
    for _ in 0..session.steps {
        let gap = match sim.rng.below(10) {
            0..=5 => sim.rng.below(400),
            6..=8 => sim.rng.below(3_000),
            _ => sim.rng.below(10_000),
        };
        sim.advance(sim.now + gap)?;
        match sim.rng.below(100) {
            0..=59 => {
                let (id, out) = sim.s.run(
                    sim.now,
                    Request { source: "m".into(), examples: vec![], options: RunOptions::default() },
                );
                if !sim.requested.insert(id) || sim.requested.iter().any(|r| *r > id) {
                    return Err(format!("run id {id} isn't new and increasing"));
                }
                sim.apply(out)?;
            }
            60..=79 => {
                if !sim.requested.is_empty() {
                    let ids: Vec<RunId> = sim.requested.iter().copied().collect();
                    let pick = ids[usize::try_from(sim.rng.below(ids.len() as u64)).expect("small")];
                    let before = sim.answered.contains_key(&pick);
                    sim.user_cancelled.insert(pick);
                    let out = if sim.rng.chance(25) {
                        sim.s.terminate(sim.now, pick)
                    } else {
                        sim.s.cancel(sim.now, pick)
                    };
                    if before && !out.is_empty() {
                        return Err(format!(
                            "cancel or terminate of answered run {pick} did something: {out:?}"
                        ));
                    }
                    sim.apply(out)?;
                }
            }
            80..=84 => {
                config.supersede = *[Supersede::Wait, Supersede::Cancel, Supersede::Kill]
                    .get(usize::try_from(sim.rng.below(3)).expect("small"))
                    .expect("in range");
                config.spare = if sim.rng.chance(50) { Spare::Warm } else { Spare::None };
                config.run_timeout = 1_000 + sim.rng.below(8_000);
                config.cancel_grace = 500 + sim.rng.below(4_000);
                config.boot_timeout = 5_000 + sim.rng.below(60_000);
                sim.run_timeout = config.run_timeout;
                // The limit on live workers changes only once a spare that is
                // no longer wanted has been terminated, which set_config does.
                let out = sim.s.set_config(sim.now, config.clone());
                sim.spare_policy = config.spare;
                sim.apply(out)?;
            }
            85..=87 => {
                // The user presses Retry: only does something when broken.
                let broken = sim.s.status() == worker_client::supervisor::Status::Broken;
                let out = sim.s.restart(sim.now);
                if !broken && !out.is_empty() {
                    return Err(format!("restart while not broken did something: {out:?}"));
                }
                sim.apply(out)?;
            }
            _ => {
                // A stray message: a duplicate or made-up answer from any worker.
                if let (Some(&w), Some(&r)) = (sim.workers.keys().last(), sim.requested.iter().next_back()) {
                    let out = sim.s.message(sim.now, w, result(r + sim.rng.below(2), Outcome::Cancelled));
                    let in_flight = sim.workers.get(&w).and_then(|x| x.running).map(|(x, _)| x);
                    if in_flight.is_none() && !out.is_empty() {
                        return Err(format!("a stray answer changed something: {out:?}"));
                    }
                    if in_flight.is_some() && !out.is_empty() {
                        // It matched the run in flight: treat it as that worker's real answer.
                        if let Some(sw) = sim.workers.get_mut(&w)
                            && sw.running.map(|(x, _)| x) == Some(r)
                        {
                            sw.running = None;
                            sim.sent_outcome.insert(r, Outcome::Cancelled);
                        }
                    }
                    if !out.is_empty() && in_flight != Some(r) && in_flight != Some(r + 1) {
                        return Err(format!(
                            "a stray answer for a run not in flight changed something: {out:?}"
                        ));
                    }
                    sim.apply(out)?;
                }
            }
        }
    }
    // Drain: workers behave from now on, and time runs on.
    sim.wild = false;
    let end = sim.now + 600_000;
    sim.advance(end)?;
    for r in &sim.requested {
        if !sim.answered.contains_key(r) {
            return Err(format!("run {r} never got an answer (in flight: {:?})", sim.s.in_flight()));
        }
    }
    Ok(())
}

#[test]
fn every_run_gets_exactly_one_answer_and_no_command_is_out_of_place() {
    fn prop(session: Session) -> TestResult {
        match simulate(&session) {
            Ok(()) => TestResult::passed(),
            Err(e) => TestResult::error(format!("{e}\n{session:?}")),
        }
    }
    qc(100, tests(3_000)).quickcheck(prop as fn(Session) -> TestResult);
}
