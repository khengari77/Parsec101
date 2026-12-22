//! QuickCheck properties of the scheduler, checked by simulation.
//!
//! Each case is a random session: a timing, a stream of edits, syntax
//! answers and Run presses at random gaps, and a simulated worker with random
//! durations and outcomes. The simulation drives the scheduler the way the UI
//! will (poll after every event, one timer at `next_wakeup`) and tracks the
//! truth independently: what is in the editors, what the worker holds
//! compiled, and what MicroHs said about each module. Every step is checked
//! against that truth.
//!
//! Whether a module compiles is fixed per module key, as it is for MicroHs:
//! the same text always gets the same verdict. The worker holds a module
//! only after compiling it successfully, and forgets it when it starts a
//! compile or is replaced, as `MhsSession` does. Some checks are stated from
//! what the user sees rather than from the rules (a red type-check badge
//! always has its error on screen once things are quiet; a rejected module
//! is never recompiled just because the test strings changed), so a rule
//! that is wrong in both the scheduler and this file can still be caught.
//!
//! Set P101_QC_SCALE to multiply every property's case count (for example
//! `P101_QC_SCALE=5 cargo test -p edit-timing --release`), P101_QC_SEED to replay a
//! seed, or QUICKCHECK_TESTS to run a fixed number of cases.

use edit_timing::*;
use quickcheck::{Arbitrary, Gen, QuickCheck, TestResult};
use std::collections::HashMap;

/// Case count: `QUICKCHECK_TESTS` if set, otherwise the property's default
/// times `P101_QC_SCALE` (CI's weekly run sets 5).
fn tests(default: u64) -> u64 {
    let env = |name: &str| std::env::var(name).ok().and_then(|s| s.parse::<u64>().ok());
    env("QUICKCHECK_TESTS").unwrap_or_else(|| default * env("P101_QC_SCALE").unwrap_or(1).max(1))
}

/// A runner for `tests` passing cases, seeded from `P101_QC_SEED` when set
/// (CI's fixed seed, so a re-run gives the same result), otherwise from a
/// random seed. The seed is printed, so a failure can be replayed with
/// `P101_QC_SEED=<seed>`. `max_tests` is raised with `tests`: quickcheck fixes
/// it at 10,000 in `QuickCheck::new`, which would silently cap a larger count.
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

/// A few keys only, so the same text comes back (undo, retyping).
const KEYS: u64 = 4;

#[derive(Clone, Debug)]
enum Act {
    Source(u64),
    Examples(u64),
    /// The parse check's answer for the current module arrives late.
    LateSyntax(SyntaxHint),
    RunButton,
    /// The UI changes the pauses.
    SetTiming(Timing),
    /// A late or duplicate report for a run that isn't in flight.
    Stray {
        pick: u64,
        ok: bool,
        outcome: Outcome,
    },
}

#[derive(Clone, Debug)]
struct UserEvent {
    gap: Millis,
    act: Act,
}

#[derive(Clone, Debug)]
struct WorkerRun {
    compile_ms: Millis,
    run_ms: Millis,
    outcome: Outcome,
    /// The worker sends the early `compiled` message.
    early: bool,
}

#[derive(Clone, Debug)]
struct Session {
    timing: Timing,
    /// Parse check answer per module key (a late answer can change it).
    syntax: Vec<SyntaxHint>,
    /// Per module key: MicroHs rejects it.
    broken: Vec<bool>,
    events: Vec<UserEvent>,
    worker: Vec<WorkerRun>,
}

fn hint(g: &mut Gen) -> SyntaxHint {
    *g.choose(&[SyntaxHint::Clean, SyntaxHint::Clean, SyntaxHint::Errors, SyntaxHint::Unknown]).unwrap()
}

fn ms(g: &mut Gen, choices: &[(Millis, Millis)]) -> Millis {
    let (lo, hi) = *g.choose(choices).unwrap();
    lo + u64::arbitrary(g) % (hi - lo + 1)
}

impl Arbitrary for UserEvent {
    fn arbitrary(g: &mut Gen) -> Self {
        // Mostly typing speed, sometimes a pause, sometimes a long break.
        let gap = ms(g, &[(0, 0), (20, 250), (20, 250), (100, 600), (200, 2500), (1000, 6000)]);
        let act = match u8::arbitrary(g) % 24 {
            0..=7 => Act::Source(u64::arbitrary(g) % KEYS),
            8..=15 => Act::Examples(u64::arbitrary(g) % KEYS),
            16..=17 => Act::LateSyntax(hint(g)),
            18..=20 => Act::RunButton,
            21 => Act::SetTiming(timing(g)),
            _ => Act::Stray { pick: u64::arbitrary(g), ok: bool::arbitrary(g), outcome: outcome(g) },
        };
        UserEvent { gap, act }
    }

    fn shrink(&self) -> Box<dyn Iterator<Item = Self>> {
        let e = self.clone();
        Box::new((e.gap > 0).then_some(UserEvent { gap: e.gap / 2, ..e }).into_iter())
    }
}

fn outcome(g: &mut Gen) -> Outcome {
    *g.choose(&[
        Outcome::Ran,
        Outcome::Ran,
        Outcome::Ran,
        Outcome::Ran,
        Outcome::CompileError,
        Outcome::RuntimeError,
        Outcome::Cancelled,
        Outcome::Timeout,
        Outcome::Crash,
    ])
    .unwrap()
}

fn timing(g: &mut Gen) -> Timing {
    if bool::arbitrary(g) {
        Timing::default()
    } else {
        let mut t = || ms(g, &[(0, 0), (1, 50), (50, 2000)]);
        Timing { examples: t(), code_clean: t(), code_errors: t(), code_unknown: t() }
    }
}

impl Arbitrary for WorkerRun {
    /// `outcome` is what happens if the module compiles: a `CompileError`
    /// here reads as `Ran`, because whether a module compiles is fixed by
    /// `Session::broken`.
    fn arbitrary(g: &mut Gen) -> Self {
        let outcome = outcome(g);
        WorkerRun {
            compile_ms: ms(g, &[(0, 0), (1, 100), (250, 600), (300, 2000)]),
            run_ms: ms(g, &[(0, 0), (1, 100), (100, 900), (500, 5000)]),
            outcome,
            early: bool::arbitrary(g),
        }
    }
}

impl Arbitrary for Session {
    fn arbitrary(g: &mut Gen) -> Self {
        let timing = timing(g);
        let syntax = (0..KEYS).map(|_| hint(g)).collect();
        let broken = (0..KEYS).map(|_| u8::arbitrary(g) % 3 == 0).collect();
        let mut worker: Vec<WorkerRun> = Arbitrary::arbitrary(g);
        if worker.is_empty() {
            worker.push(WorkerRun { compile_ms: 400, run_ms: 300, outcome: Outcome::Ran, early: true });
        }
        Session { timing, syntax, broken, events: Arbitrary::arbitrary(g), worker }
    }

    fn shrink(&self) -> Box<dyn Iterator<Item = Self>> {
        let s = self.clone();
        let fewer_events = self.events.shrink().map({
            let s = s.clone();
            move |events| Session { events, ..s.clone() }
        });
        let fewer_runs =
            self.worker.shrink().filter(|w| !w.is_empty()).map(move |worker| Session { worker, ..s.clone() });
        Box::new(fewer_events.chain(fewer_runs))
    }
}

/// The simulated worker's run in flight.
struct Busy {
    run: StartRun,
    compiles: bool,
    compiled_at: Millis,
    early_sent: bool,
    finish_at: Millis,
    outcome: Outcome,
    early: bool,
}

/// What the simulation saw, for the end-of-session checks.
struct Report {
    starts: usize,
    end: Millis,
    last_event: Millis,
}

fn fail(msg: String) -> Result<Report, String> {
    Err(msg)
}

/// Run one session; `Err` names the first broken rule.
fn simulate(s: &Session) -> Result<Report, String> {
    let mut timing = s.timing;
    let syntax_of = |table: &[SyntaxHint], k: u64| table[k as usize];
    let mut syntax = s.syntax.clone();
    let mut current = Snapshot { source: 0, examples: 0 };
    let mut sched = Scheduler::new(timing, current, syntax_of(&syntax, 0));

    // Truth kept by the simulation, independent of the scheduler.
    let mut worker_holds: Option<u64> = None;
    let mut truth: HashMap<u64, bool> = HashMap::new();
    let mut last_edit: Option<Millis> = None;
    // The state the Run button was pressed on, until its run starts or the
    // editors move to another state.
    let mut pressed: Option<Snapshot> = None;
    let mut last_started: Option<Snapshot> = None;
    let mut last_finished: Option<(RunId, Snapshot, Outcome)> = None;
    let mut busy: Option<Busy> = None;
    let mut last_results_id = 0;
    let mut last_problem_id = 0;
    let mut starts = 0usize;
    let mut next_run = 0usize;

    let longest = |t: &Timing| t.examples.max(t.code_clean).max(t.code_errors).max(t.code_unknown);
    let max_pause = s
        .events
        .iter()
        .filter_map(|e| if let Act::SetTiming(t) = &e.act { Some(longest(t)) } else { None })
        .fold(longest(&timing), Millis::max);
    let mut at = 0;
    let user: Vec<(Millis, Act)> = s
        .events
        .iter()
        .map(|e| {
            at += e.gap;
            (at, e.act.clone())
        })
        .collect();
    let last_event = user.last().map_or(0, |(t, _)| *t);
    let mut ui = 0usize;
    let mut now: Millis = 0;

    for _step in 0..100_000 {
        let next_user = user.get(ui).map(|(t, _)| *t);
        let next_worker = busy
            .as_ref()
            .map(|b| if b.compiles && b.early && !b.early_sent { b.compiled_at } else { b.finish_at });
        let wake = sched.next_wakeup().map(|t| t.max(now));
        let Some(t) = [next_user, next_worker, wake].into_iter().flatten().min() else { break };
        if t < now {
            return fail(format!("time went backwards: {t} < {now}"));
        }
        now = t;

        // 1. The worker reports.
        if let Some(b) = busy.as_mut() {
            if b.compiles && b.early && !b.early_sent && b.compiled_at <= now {
                b.early_sent = true;
                let ok = b.outcome.compiled().unwrap_or(true);
                truth.insert(b.run.snapshot.source, ok);
                worker_holds = ok.then_some(b.run.snapshot.source);
                sched.compiled(b.run.id, ok);
            } else if b.finish_at <= now {
                let b = busy.take().unwrap();
                if b.compiles
                    && !b.early_sent
                    && let Some(ok) = b.outcome.compiled()
                {
                    truth.insert(b.run.snapshot.source, ok);
                    worker_holds = ok.then_some(b.run.snapshot.source);
                }
                if b.outcome.replaced_worker() {
                    worker_holds = None;
                }
                sched.finished(b.run.id, b.outcome);
                last_finished = Some((b.run.id, b.run.snapshot, b.outcome));
                let v = sched.view();
                if let Some(p) = v.problem
                    && p.id == b.run.id
                    && !reports_on(b.outcome, b.run.snapshot, current)
                {
                    return fail(format!("error for superseded run {} shown", b.run.id));
                }
                if b.outcome == Outcome::Ran && v.results.map(|r| r.id) != Some(b.run.id) {
                    return fail(format!("results of run {} not shown", b.run.id));
                }
            }
        }

        // 2. The user acts (everything due at this time).
        while let Some((t, act)) = user.get(ui) {
            if *t > now {
                break;
            }
            match act {
                Act::Source(k) => {
                    current.source = *k;
                    pressed = pressed.filter(|p| *p == current);
                    sched.edit(now, Edit::Source { key: *k, syntax: syntax_of(&syntax, *k) });
                    last_edit = Some(now);
                }
                Act::Examples(k) => {
                    current.examples = *k;
                    pressed = pressed.filter(|p| *p == current);
                    sched.edit(now, Edit::Examples { key: *k });
                    last_edit = Some(now);
                }
                Act::LateSyntax(h) => {
                    syntax[current.source as usize] = *h;
                    sched.set_syntax(current.source, *h);
                }
                Act::RunButton => {
                    pressed = Some(current);
                    sched.run_now();
                }
                Act::SetTiming(t) => {
                    timing = *t;
                    sched.set_timing(*t);
                }
                Act::Stray { pick, ok, outcome } => {
                    // Any id from 0 to two past the last run, except the run
                    // in flight.
                    let ids: Vec<RunId> = (0..=starts as RunId + 2)
                        .filter(|id| busy.as_ref().is_none_or(|b| b.run.id != *id))
                        .collect();
                    let id = ids[(*pick % ids.len() as u64) as usize];
                    let before = sched.view();
                    sched.compiled(id, *ok);
                    sched.finished(id, *outcome);
                    if sched.view() != before {
                        return fail(format!("a report for run {id}, not in flight, changed the view"));
                    }
                }
            }
            ui += 1;
        }

        // 3. Poll, as the UI does after every event and timer.
        let needs_compile = worker_holds != Some(current.source);
        let expected_pause = if !needs_compile {
            timing.examples
        } else {
            match syntax_of(&syntax, current.source) {
                SyntaxHint::Clean => timing.code_clean,
                SyntaxHint::Errors => timing.code_errors,
                SyntaxHint::Unknown => timing.code_unknown,
            }
        };
        let due = last_edit.map_or(0, |e| e + expected_pause);
        let pressed_now = pressed == Some(current);
        // The last run started ended in a compile error for this module, so
        // a run with other test strings would only repeat it.
        let holds = busy.is_none()
            && last_finished.is_some_and(|(id, snap, o)| {
                id == starts as RunId && o == Outcome::CompileError && snap.source == current.source
            });
        let wanted = pressed_now || (last_started != Some(current) && !holds);
        let polled = sched.poll(now);
        match polled {
            Some(run) => {
                if let Some(b) = &busy {
                    return fail(format!("run {} started while run {} in flight", run.id, b.run.id));
                }
                if run.snapshot != current {
                    return fail(format!(
                        "run {} is for {:?}, editors hold {:?}",
                        run.id, run.snapshot, current
                    ));
                }
                if !wanted {
                    return fail(format!("run {} repeats the last run without a Run press", run.id));
                }
                if !pressed_now && now < due {
                    return fail(format!("run {} started at {now}, before the pause ended at {due}", run.id));
                }
                let expect_kind = if needs_compile { RunKind::Compile } else { RunKind::ExamplesOnly };
                if run.kind != expect_kind {
                    return fail(format!(
                        "run {} predicted {:?}, the worker will do {:?}",
                        run.id, run.kind, expect_kind
                    ));
                }
                if needs_compile
                    && truth.get(&current.source) == Some(&false)
                    && !pressed_now
                    && last_started.is_some_and(|l| l.source == current.source)
                {
                    return fail(format!("run {} recompiles a module MicroHs just rejected", run.id));
                }
                pressed = None;
                last_started = Some(current);
                starts += 1;
                let spec = &s.worker[next_run % s.worker.len()];
                next_run += 1;
                // The worker only fails to compile when it compiles, and then
                // exactly when the module is broken.
                let outcome = match (needs_compile && s.broken[current.source as usize], spec.outcome) {
                    (true, _) => Outcome::CompileError,
                    (false, Outcome::CompileError) => Outcome::Ran,
                    (false, o) => o,
                };
                let compile_ms = if needs_compile { spec.compile_ms } else { 0 };
                if needs_compile {
                    worker_holds = None;
                }
                busy = Some(Busy {
                    run,
                    compiles: needs_compile,
                    compiled_at: now + compile_ms,
                    early_sent: false,
                    finish_at: now
                        + compile_ms
                        + if outcome == Outcome::CompileError { 0 } else { spec.run_ms },
                    outcome,
                    early: spec.early,
                });
            }
            None => {
                // Promptness: an idle worker never waits past the pause.
                if busy.is_none() && wanted && (pressed_now || now >= due) {
                    return fail(format!("idle at {now} with a run due at {due} (pressed: {pressed_now})"));
                }
                if busy.is_none() && wanted && !pressed_now && sched.next_wakeup() != Some(due) {
                    return fail(format!("timer set for {:?}, run due at {due}", sched.next_wakeup()));
                }
            }
        }

        // 4. The view matches the truth.
        let v = sched.view();
        if v.running != busy.is_some() {
            return fail(format!("running = {} but worker busy = {}", v.running, busy.is_some()));
        }
        let holds = busy.is_none()
            && last_finished.is_some_and(|(id, snap, o)| {
                id == starts as RunId && o == Outcome::CompileError && snap.source == current.source
            });
        let wanted = pressed == Some(current) || (last_started != Some(current) && !holds);
        if v.pending != wanted {
            return fail(format!("pending = {} at {now}", v.pending));
        }
        for (what, shown) in [("results", v.results), ("problem", v.problem)] {
            if let Some(r) = shown
                && r.stale == reports_on(r.outcome, r.snapshot, current)
            {
                return fail(format!("{what} of run {} stale = {}", r.id, r.stale));
            }
        }
        if let Some(r) = v.results {
            if r.id < last_results_id {
                return fail(format!("results went back from run {last_results_id} to {}", r.id));
            }
            if r.outcome != Outcome::Ran {
                return fail(format!("results show run {} which ended {:?}", r.id, r.outcome));
            }
            last_results_id = r.id;
        }
        if let Some(p) = v.problem {
            if p.id < last_problem_id {
                return fail(format!("problem went back from run {last_problem_id} to {}", p.id));
            }
            if v.results.is_some_and(|r| r.id > p.id) {
                return fail(format!("problem of run {} shown after newer results", p.id));
            }
            last_problem_id = p.id;
        }
        let compiling_now = busy
            .as_ref()
            .is_some_and(|b| b.compiles && !b.early_sent && b.run.snapshot.source == current.source);
        let expect_tc = if compiling_now {
            TypeCheck::Checking
        } else {
            match truth.get(&current.source) {
                Some(true) => TypeCheck::Ok,
                Some(false) => TypeCheck::Failed,
                None => TypeCheck::Unknown,
            }
        };
        // The scheduler remembers a bounded number of verdicts; with four
        // keys it never forgets one.
        if v.type_check != expect_tc {
            return fail(format!("type check {:?}, truth {:?} at {now}", v.type_check, expect_tc));
        }
        if v.syntax != syntax_of(&syntax, current.source) {
            return fail(format!("syntax {:?} for module {}", v.syntax, current.source));
        }
        // A red badge with nothing going on always has its error on screen.
        if v.type_check == TypeCheck::Failed
            && !v.running
            && !v.pending
            && !v.problem.is_some_and(|p| p.outcome == Outcome::CompileError && !p.stale)
        {
            return fail(format!("type check Failed at {now} but no compile error shown: {v:?}"));
        }
    }

    // The session is over and everything has settled.
    if busy.is_some() || sched.next_wakeup().is_some() {
        return fail("did not settle".into());
    }
    let holds = last_finished.is_some_and(|(id, snap, o)| {
        id == starts as RunId && o == Outcome::CompileError && snap.source == current.source
    });
    if last_started != Some(current) && !holds {
        return fail(format!("ended without running the final state {current:?}"));
    }
    let v = sched.view();
    if v.pending || v.running {
        return fail("ended pending or running".into());
    }
    let last_id = starts as RunId;
    let shows_final = v.results.is_some_and(|r| r.id == last_id && !r.stale && v.problem.is_none())
        || v.problem.is_some_and(|p| p.id == last_id && !p.stale);
    if !shows_final {
        return fail(format!("final run {last_id} not on screen: {v:?}"));
    }
    let longest_run = s.worker.iter().map(|w| w.compile_ms + w.run_ms).max().unwrap_or(0);
    let bound = last_event + max_pause + 2 * longest_run;
    if now > bound {
        return fail(format!("settled at {now}, later than {bound}"));
    }
    Ok(Report { starts, end: now, last_event })
}

/// A finished run reports on the editors' state: for a compile error, which
/// depends only on the module, the same module; otherwise the same module
/// and test strings.
fn reports_on(outcome: Outcome, ran: Snapshot, current: Snapshot) -> bool {
    if outcome == Outcome::CompileError { ran.source == current.source } else { ran == current }
}

#[test]
fn sessions_follow_every_rule() {
    fn prop(s: Session) -> TestResult {
        match simulate(&s) {
            Ok(_) => TestResult::passed(),
            Err(e) => TestResult::error(e),
        }
    }
    qc(60, tests(20_000)).quickcheck(prop as fn(Session) -> TestResult);
}

/// Busy typing with the default timing: a burst of edits closer together
/// than every pause starts no run until the burst ends, then exactly one
/// (or two if the worker was already busy at the start of the burst).
#[test]
fn bursts_start_at_most_one_run() {
    fn prop(gaps: Vec<u8>, examples_only: bool) -> TestResult {
        if gaps.is_empty() {
            return TestResult::discard();
        }
        let mut events = vec![UserEvent { gap: 10_000, act: Act::Examples(1) }];
        let mut k = 1;
        for g in &gaps {
            k = (k + 1) % KEYS;
            let act = if examples_only { Act::Examples(k) } else { Act::Source(k) };
            events.push(UserEvent { gap: (*g as Millis) % 200, act });
        }
        let s = Session {
            timing: Timing::default(),
            syntax: vec![SyntaxHint::Clean; KEYS as usize],
            broken: vec![false; KEYS as usize],
            events,
            worker: vec![WorkerRun { compile_ms: 400, run_ms: 300, outcome: Outcome::Ran, early: true }],
        };
        match simulate(&s) {
            // The initial run, the run of the first examples edit, and at most
            // two for the burst.
            Ok(r) => TestResult::from_bool(r.starts <= 4 && r.end >= r.last_event),
            Err(e) => TestResult::error(e),
        }
    }
    qc(100, tests(5000)).quickcheck(prop as fn(Vec<u8>, bool) -> TestResult);
}
