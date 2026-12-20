//! Fixed scenarios for the supervisor: one rule each.

use worker_client::protocol::{CrashKind, Engine, EngineInfo, FromWorker, Outcome, RunOptions, ToWorker};
use worker_client::supervisor::{
    Answer, Command, Config, Request, Spare, Status, Supersede, Supervisor, WorkerId,
};

fn engine() -> Engine {
    Engine { id: "test".into(), build_url: "b/".into(), harness_url: "h.hs".into(), harness_version: 1 }
}

fn config(supersede: Supersede, spare: Spare) -> Config {
    Config { supersede, spare, recycle_after: None, ..Config::new(engine()) }
}

fn req(src: &str) -> Request {
    Request { source: src.into(), examples: vec!["1".into()], options: RunOptions::default() }
}

fn ready() -> FromWorker {
    FromWorker::Ready {
        boot_ms: 1.0,
        engine: EngineInfo { id: "test".into(), harness_version: 1 },
        heap: "32M".into(),
        stack: None,
        memory_bytes: 0,
    }
}

fn result(run: u64) -> FromWorker {
    FromWorker::Result {
        run_id: run,
        outcome: Outcome::Run { json: "{}".into() },
        timings: serde_json::Map::new(),
    }
}

fn cancelled(run: u64) -> FromWorker {
    FromWorker::Result { run_id: run, outcome: Outcome::Cancelled, timings: serde_json::Map::new() }
}

fn spawned(out: &[Command]) -> Vec<WorkerId> {
    out.iter()
        .filter_map(|c| if let Command::Spawn { worker, .. } = c { Some(*worker) } else { None })
        .collect()
}

fn terminated(out: &[Command]) -> Vec<WorkerId> {
    out.iter()
        .filter_map(|c| if let Command::Terminate { worker } = c { Some(*worker) } else { None })
        .collect()
}

fn posted_runs(out: &[Command]) -> Vec<(WorkerId, u64)> {
    out.iter()
        .filter_map(|c| match c {
            Command::Post { worker, msg: ToWorker::Run { run_id, .. } } => Some((*worker, *run_id)),
            _ => None,
        })
        .collect()
}

fn posted_cancels(out: &[Command]) -> Vec<(WorkerId, u64)> {
    out.iter()
        .filter_map(|c| match c {
            Command::Post { worker, msg: ToWorker::Cancel { run_id } } => Some((*worker, *run_id)),
            _ => None,
        })
        .collect()
}

fn finished(out: &[Command]) -> Vec<(u64, Answer)> {
    out.iter()
        .filter_map(|c| {
            if let Command::Finished { run, answer } = c { Some((*run, answer.clone())) } else { None }
        })
        .collect()
}

/// A supervisor whose first worker (1) has booted.
fn booted(cfg: Config) -> Supervisor {
    let (mut s, out) = Supervisor::new(cfg, 0);
    assert_eq!(spawned(&out), vec![1]);
    assert!(s.message(10, 1, ready()).is_empty());
    s
}

#[test]
fn the_first_worker_gets_init_with_the_settings() {
    let (_, out) = Supervisor::new(Config::new(engine()), 0);
    match &out[..] {
        [Command::Spawn { worker: 1, init: ToWorker::Init { heap, stack, engine: e } }] => {
            assert_eq!(heap, "32M");
            assert_eq!(stack.as_deref(), Some("4M"));
            assert_eq!(e, &engine());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_run_waits_for_the_boot_and_is_answered_once() {
    let (mut s, _) = Supervisor::new(Config::new(engine()), 0);
    let (r, out) = s.run(5, req("a"));
    assert!(posted_runs(&out).is_empty(), "sent before the worker booted");
    assert_eq!(s.status(), Status::Booting);
    let out = s.message(800, 1, ready());
    assert_eq!(posted_runs(&out), vec![(1, r)]);
    assert_eq!(s.status(), Status::Running);
    let out = s.message(900, 1, FromWorker::Compiled { run_id: r, ok: true });
    assert_eq!(out, vec![Command::Compiled { run: r, ok: true }]);
    let out = s.message(1500, 1, result(r));
    assert_eq!(finished(&out), vec![(r, Answer::Done { outcome: Outcome::Run { json: "{}".into() } })]);
    // A duplicate answer changes nothing.
    assert!(s.message(1600, 1, result(r)).is_empty());
    assert_eq!(s.status(), Status::Idle);
}

#[test]
fn a_newer_waiting_run_supersedes_the_older_waiting_one() {
    let mut s = booted(config(Supersede::Wait, Spare::None));
    let (a, _) = s.run(20, req("a"));
    let (b, out) = s.run(30, req("b"));
    assert!(finished(&out).is_empty(), "the run in flight is waited for");
    let (c, out) = s.run(40, req("c"));
    assert_eq!(finished(&out), vec![(b, Answer::Superseded)]);
    let out = s.message(500, 1, result(a));
    assert_eq!(finished(&out).len(), 1);
    assert_eq!(posted_runs(&out), vec![(1, c)]);
}

#[test]
fn cancel_policy_cancels_the_run_in_flight_and_keeps_the_worker() {
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    let (a, _) = s.run(20, req("a"));
    let (b, out) = s.run(30, req("b"));
    assert_eq!(posted_cancels(&out), vec![(1, a)]);
    // A compiled message for a cancelled run isn't passed on.
    assert!(s.message(40, 1, FromWorker::Compiled { run_id: a, ok: true }).is_empty());
    let out = s.message(60, 1, cancelled(a));
    assert_eq!(finished(&out), vec![(a, Answer::Superseded)]);
    assert_eq!(posted_runs(&out), vec![(1, b)]);
    assert!(terminated(&out).is_empty());
}

#[test]
fn a_cancel_that_isnt_answered_within_the_grace_kills_the_worker() {
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    let (a, _) = s.run(20, req("a"));
    let (b, _) = s.run(30, req("b"));
    assert_eq!(s.next_wakeup(), Some(30 + 3_000));
    let out = s.tick(30 + 2_999);
    assert!(out.is_empty());
    let out = s.tick(30 + 3_000);
    assert_eq!(finished(&out), vec![(a, Answer::Superseded)]);
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(spawned(&out), vec![2]);
    // The late answer from the killed worker changes nothing.
    assert!(s.message(2000, 1, cancelled(a)).is_empty());
    let out = s.message(2500, 2, ready());
    assert_eq!(posted_runs(&out), vec![(2, b)]);
}

#[test]
fn kill_policy_terminates_at_once_and_uses_the_spare() {
    let mut s = booted(config(Supersede::Kill, Spare::Warm));
    let (a, _) = s.run(20, req("a"));
    // The spare starts only after the first answer.
    let out = s.message(500, 1, result(a));
    assert_eq!(spawned(&out), vec![2]);
    s.message(900, 2, ready());
    let (b, _) = s.run(1000, req("b"));
    let (c, out) = s.run(1010, req("c"));
    assert_eq!(finished(&out), vec![(b, Answer::Superseded)]);
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(posted_runs(&out), vec![(2, c)], "the spare takes the run at once");
    assert_eq!(s.workers(), vec![2]);
    // A new spare after the next answer.
    let out = s.message(1500, 2, result(c));
    assert_eq!(spawned(&out), vec![3]);
}

#[test]
fn a_timeout_with_cancel_keeps_the_worker_when_the_cancel_lands() {
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    let (a, _) = s.run(20, req("loop"));
    assert_eq!(s.next_wakeup(), Some(5_020));
    let out = s.tick(5_020);
    assert_eq!(posted_cancels(&out), vec![(1, a)]);
    let out = s.message(5_040, 1, cancelled(a));
    assert_eq!(finished(&out), vec![(a, Answer::TimedOut)]);
    assert!(terminated(&out).is_empty());
    assert_eq!(s.status(), Status::Idle);
}

#[test]
fn a_timeout_with_wait_kills_the_worker() {
    let mut s = booted(config(Supersede::Wait, Spare::None));
    let (a, _) = s.run(20, req("loop"));
    let out = s.tick(5_020);
    assert_eq!(finished(&out), vec![(a, Answer::TimedOut)]);
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(spawned(&out), vec![2]);
}

#[test]
fn a_crash_answers_the_run_and_replaces_the_worker() {
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    let (a, _) = s.run(20, req("deep"));
    let (b, _) = s.run(30, req("b"));
    let out =
        s.message(40, 1, FromWorker::Crash { kind: CrashKind::Stack, reason: "ERR: stack overflow".into() });
    // The run in flight was being cancelled for b, so it is answered as superseded.
    assert_eq!(finished(&out), vec![(a, Answer::Superseded)]);
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(spawned(&out), vec![2]);
    let out = s.message(900, 2, ready());
    assert_eq!(posted_runs(&out), vec![(2, b)]);
    let out =
        s.message(1000, 2, FromWorker::Crash { kind: CrashKind::Oom, reason: "ERR: Out of memory".into() });
    assert_eq!(
        finished(&out),
        vec![(b, Answer::Crashed { kind: CrashKind::Oom, reason: "ERR: Out of memory".into() })]
    );
}

#[test]
fn user_cancel_of_a_waiting_run_answers_at_once() {
    let mut s = booted(config(Supersede::Wait, Spare::None));
    let (_a, _) = s.run(20, req("a"));
    let (b, _) = s.run(30, req("b"));
    let out = s.cancel(40, b);
    assert_eq!(finished(&out), vec![(b, Answer::Cancelled)]);
    assert!(s.cancel(50, b).is_empty(), "a second cancel does nothing");
}

#[test]
fn user_cancel_of_the_run_in_flight_answers_cancelled() {
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    let (a, _) = s.run(20, req("a"));
    let out = s.cancel(30, a);
    assert_eq!(posted_cancels(&out), vec![(1, a)]);
    // A result that crosses the cancel still answers the run as cancelled.
    let out = s.message(35, 1, result(a));
    assert_eq!(finished(&out), vec![(a, Answer::Cancelled)]);
}

#[test]
fn repeated_boot_failures_break_the_supervisor() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    let (a, _) = s.run(1, req("a"));
    let out = s.worker_error(10, 1, CrashKind::Load, "404".into());
    assert_eq!(spawned(&out), vec![2]);
    let out = s.tick(10 + 60_000);
    assert_eq!(spawned(&out), vec![3], "a boot timeout counts as a failure too");
    let out =
        s.message(60_100, 3, FromWorker::Crash { kind: CrashKind::Protocol, reason: "protocol 2".into() });
    assert!(spawned(&out).is_empty());
    assert!(matches!(&finished(&out)[..], [(r, Answer::Broken { .. })] if *r == a));
    assert_eq!(s.status(), Status::Broken);
    let (b, out) = s.run(60_200, req("b"));
    assert!(matches!(&finished(&out)[..], [(r, Answer::Broken { .. })] if *r == b));
    assert_eq!(s.next_wakeup(), None);
}

#[test]
fn a_good_boot_resets_the_failure_count() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    s.worker_error(10, 1, CrashKind::Load, "x".into());
    s.worker_error(20, 2, CrashKind::Load, "x".into());
    s.message(30, 3, ready());
    let (a, _) = s.run(40, req("a"));
    s.message(50, 3, FromWorker::Crash { kind: CrashKind::Trap, reason: "x".into() });
    s.worker_error(60, 4, CrashKind::Load, "x".into());
    s.worker_error(70, 5, CrashKind::Load, "x".into());
    assert_ne!(s.status(), Status::Broken);
    let _ = a;
}

#[test]
fn messages_from_unknown_or_replaced_workers_are_ignored() {
    let mut s = booted(config(Supersede::Kill, Spare::None));
    let (a, _) = s.run(20, req("a"));
    assert!(s.message(30, 99, result(a)).is_empty());
    let _ = s.cancel(40, a);
    assert!(s.message(50, 1, result(a)).is_empty());
    assert!(s.message(60, 1, FromWorker::Crash { kind: CrashKind::Exit, reason: "x".into() }).is_empty());
}

#[test]
fn switching_the_spare_off_terminates_it() {
    let mut s = booted(config(Supersede::Cancel, Spare::Warm));
    let (a, _) = s.run(20, req("a"));
    s.message(30, 1, result(a));
    assert_eq!(s.workers(), vec![1, 2]);
    let out = s.set_config(40, config(Supersede::Cancel, Spare::None));
    assert_eq!(terminated(&out), vec![2]);
    assert_eq!(s.workers(), vec![1]);
}

#[test]
fn a_worker_that_compiled_enough_is_replaced_when_idle_with_nothing_waiting() {
    let mut s = booted(Config { recycle_after: Some(2), ..config(Supersede::Cancel, Spare::None) });
    let (a, _) = s.run(20, req("a"));
    s.message(30, 1, FromWorker::Compiled { run_id: a, ok: true });
    let out = s.message(40, 1, result(a));
    assert!(terminated(&out).is_empty(), "one compile is not enough");
    let (b, _) = s.run(50, req("b"));
    s.message(60, 1, FromWorker::Compiled { run_id: b, ok: true });
    // A run waits when b finishes: it goes to the same worker first.
    let (c, _) = s.run(70, req("c"));
    let out = s.message(80, 1, result(b));
    assert_eq!(posted_runs(&out), vec![(1, c)]);
    assert!(terminated(&out).is_empty());
    // c only ran the harness (no compile); now the worker is idle and nothing waits.
    let out = s.message(90, 1, result(c));
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(spawned(&out), vec![2]);
    assert_eq!(s.status(), Status::Booting);
    let (d, _) = s.run(100, req("d"));
    let out = s.message(900, 2, ready());
    assert_eq!(posted_runs(&out), vec![(2, d)]);
}
