//! Fixed scenarios for the supervisor: one rule each.

use worker_client::protocol::{CrashKind, Engine, EngineInfo, FromWorker, Outcome, RunOptions, ToWorker};
use worker_client::supervisor::{
    Answer, Command, Config, Request, Spare, Status, Supersede, Supervisor, WorkerId,
};

fn engine() -> Engine {
    Engine { id: "test".into(), build_url: "b/".into(), harness_url: "h.hs".into(), harness_version: 1 }
}

fn config(supersede: Supersede, spare: Spare) -> Config {
    Config { supersede, spare, recycle_after: None, recycle_after_runs: None, ..Config::new(engine()) }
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
    let out = s.message(900, 1, FromWorker::Compiled { run_id: r, ok: true, cached: false });
    assert_eq!(out, vec![Command::Compiled { run: r, ok: true, cached: false }]);
    let out = s.message(1500, 1, result(r));
    assert_eq!(
        finished(&out),
        vec![(
            r,
            Answer::Done { outcome: Outcome::Run { json: "{}".into() }, timings: serde_json::Map::new() }
        )]
    );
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
    // A compiled message for a cancelled run is passed on: the worker keeps
    // the module through the cancel.
    let out = s.message(40, 1, FromWorker::Compiled { run_id: a, ok: true, cached: false });
    assert_eq!(out, vec![Command::Compiled { run: a, ok: true, cached: false }]);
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
fn terminate_ends_a_run_at_once_whatever_the_policy() {
    // For a run Ctrl-C can't stop, such as one that is still compiling.
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    let (a, _) = s.run(20, req("a"));
    let out = s.terminate(500, a);
    assert_eq!(finished(&out), vec![(a, Answer::Cancelled)]);
    assert!(posted_cancels(&out).is_empty(), "no Ctrl-C");
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(spawned(&out), vec![2]);
    let (b, out) = s.run(600, req("b"));
    assert!(posted_runs(&out).is_empty(), "waits for the new worker");
    let out = s.message(900, 2, ready());
    assert_eq!(posted_runs(&out), vec![(2, b)]);
    assert!(s.terminate(1000, a).is_empty(), "an answered run is ignored");
    // A run whose cancel is pending keeps that cancel's answer.
    let (c, _) = s.run(1100, req("c"));
    let out = s.terminate(1200, b);
    assert_eq!(finished(&out), vec![(b, Answer::Superseded)]);
    let out = s.terminate(1300, c);
    assert_eq!(finished(&out), vec![(c, Answer::Cancelled)], "a waiting run is dropped");
    assert!(terminated(&out).is_empty());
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
fn repeated_boot_failures_back_off_then_break_the_supervisor() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    let (a, _) = s.run(1, req("a"));
    let out = s.worker_error(10, 1, CrashKind::Load, "404".into());
    assert!(spawned(&out).is_empty(), "the retry waits");
    assert_eq!(s.status(), Status::Booting);
    assert_eq!(s.next_wakeup(), Some(1_010), "1 s after the first failure");
    assert!(s.tick(1_009).is_empty());
    let out = s.tick(1_010);
    assert_eq!(spawned(&out), vec![2]);
    let out = s.tick(1_010 + 60_000);
    assert!(spawned(&out).is_empty(), "a boot timeout counts as a failure too");
    assert_eq!(s.next_wakeup(), Some(61_010 + 3_000), "then 3 s");
    let out = s.tick(64_010);
    assert_eq!(spawned(&out), vec![3]);
    let out = s.message(64_100, 3, FromWorker::Crash { kind: CrashKind::Trap, reason: "trap".into() });
    assert!(spawned(&out).is_empty());
    assert!(matches!(&finished(&out)[..], [(r, Answer::Broken { .. })] if *r == a));
    assert_eq!(s.status(), Status::Broken);
    let (b, out) = s.run(64_200, req("b"));
    assert!(matches!(&finished(&out)[..], [(r, Answer::Broken { .. })] if *r == b));
    assert_eq!(s.next_wakeup(), None);
    assert!(s.workers().is_empty());
}

#[test]
fn restart_after_broken_starts_over() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    assert!(s.restart(5).is_empty(), "not broken: nothing to do");
    s.worker_error(10, 1, CrashKind::Protocol, "protocol 2".into());
    assert_eq!(s.status(), Status::Broken);
    let out = s.restart(20);
    assert_eq!(spawned(&out), vec![2]);
    assert_eq!(s.status(), Status::Booting);
    let (a, _) = s.run(30, req("a"));
    let out = s.message(40, 2, ready());
    assert_eq!(posted_runs(&out), vec![(2, a)]);
}

#[test]
fn another_protocol_breaks_at_once() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    let (a, _) = s.run(1, req("a"));
    let out = s.worker_error(10, 1, CrashKind::Protocol, "the worker speaks protocol 2".into());
    assert!(spawned(&out).is_empty());
    assert!(
        matches!(&finished(&out)[..], [(r, Answer::Broken { reason, kind: Some(CrashKind::Protocol) })] if *r == a && reason.contains("protocol 2"))
    );
    assert_eq!(s.status(), Status::Broken);
}

#[test]
fn a_worker_that_dies_after_ready_before_any_run_is_a_failed_boot() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    s.message(10, 1, ready());
    let out = s.message(20, 1, FromWorker::Crash { kind: CrashKind::Trap, reason: "x".into() });
    assert!(spawned(&out).is_empty(), "backs off like a failed boot");
    assert_eq!(s.next_wakeup(), Some(1_020));
}

#[test]
fn a_run_resets_the_failure_count() {
    let (mut s, _) = Supervisor::new(config(Supersede::Cancel, Spare::None), 0);
    s.worker_error(10, 1, CrashKind::Load, "x".into());
    s.tick(1_010);
    s.worker_error(1_020, 2, CrashKind::Load, "x".into());
    s.tick(4_020);
    s.message(4_030, 3, ready());
    let (a, out) = s.run(4_040, req("a"));
    assert_eq!(posted_runs(&out), vec![(3, a)]);
    // A crash in a run is the module's doing, not a failed boot.
    let out = s.message(4_050, 3, FromWorker::Crash { kind: CrashKind::Trap, reason: "x".into() });
    assert_eq!(spawned(&out), vec![4], "replaced at once");
    s.worker_error(4_060, 4, CrashKind::Load, "x".into());
    s.tick(5_060);
    s.worker_error(5_070, 5, CrashKind::Load, "x".into());
    assert_ne!(s.status(), Status::Broken, "two failures since the last run");
}

#[test]
fn spare_boot_failures_never_break_a_working_supervisor() {
    let mut s = booted(config(Supersede::Cancel, Spare::Warm));
    let mut next = 2;
    for t in 0..5 {
        let (r, _) = s.run(100 + t * 100, req("a"));
        let out = s.message(110 + t * 100, 1, result(r));
        let sp = spawned(&out);
        if t < 3 {
            assert_eq!(sp, vec![next]);
            s.worker_error(120 + t * 100, next, CrashKind::Load, "x".into());
            next += 1;
        } else {
            assert!(sp.is_empty(), "no more spares after 3 failures");
        }
        assert_ne!(s.status(), Status::Broken);
    }
    assert_eq!(s.workers(), vec![1]);
}

#[test]
fn done_carries_the_timings_and_ready_info_is_kept() {
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    assert_eq!(s.ready_info().map(|i| i.boot_ms), Some(1.0));
    let (a, _) = s.run(20, req("a"));
    let mut timings = serde_json::Map::new();
    timings.insert("compile".into(), serde_json::json!(812.5));
    let out = s.message(
        30,
        1,
        FromWorker::Result { run_id: a, outcome: Outcome::Run { json: "{}".into() }, timings },
    );
    let [(_, answer)] = &finished(&out)[..] else { panic!("one answer") };
    assert_eq!(answer.timing("compile"), Some(812.5));
    assert_eq!(answer.timing("run"), None);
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
fn a_worker_that_ran_enough_is_replaced_even_without_compiles() {
    // A backstop: runs that change only the examples no longer grow the REPL.
    let mut s = booted(Config { recycle_after_runs: Some(3), ..config(Supersede::Cancel, Spare::None) });
    for (i, t) in [20, 40].into_iter().enumerate() {
        let (r, _) = s.run(t, req(&i.to_string()));
        let out = s.message(t + 10, 1, result(r));
        assert!(terminated(&out).is_empty(), "{} runs are not enough", i + 1);
    }
    // A cancelled run counts: the harness had started.
    let (c, _) = s.run(60, req("c"));
    s.cancel(65, c);
    let out = s.message(70, 1, cancelled(c));
    assert_eq!(spawned(&out), vec![2]);
    let out = s.message(900, 2, ready());
    assert_eq!(terminated(&out), vec![1]);
}

#[test]
fn by_default_a_worker_that_only_ran_examples_is_replaced_after_500_runs() {
    // With the REPL's history gone, a run that changes only the examples
    // costs the same after 500 runs as at the start, so the run limit is only
    // a backstop.
    let mut s = booted(Config { spare: Spare::None, ..Config::new(engine()) });
    for i in 1..=500u64 {
        let (r, _) = s.run(i * 10, req("a"));
        let out = s.message(i * 10 + 5, 1, result(r));
        if i < 500 {
            assert!(spawned(&out).is_empty(), "replaced after {i} runs");
        } else {
            // The replacement boots first, and takes over once ready.
            assert_eq!(spawned(&out), vec![2]);
            assert!(terminated(&out).is_empty());
        }
    }
    assert_eq!(terminated(&s.message(10_000, 2, ready())), vec![1]);
}

#[test]
fn a_skipped_import_is_not_counted_as_a_compile() {
    let mut s = booted(Config { recycle_after: Some(1), ..config(Supersede::Cancel, Spare::None) });
    let (a, _) = s.run(20, req("a"));
    let out = s.message(30, 1, FromWorker::Compiled { run_id: a, ok: true, cached: true });
    assert_eq!(out, vec![Command::Compiled { run: a, ok: true, cached: true }]);
    let out = s.message(40, 1, result(a));
    assert!(terminated(&out).is_empty());
}

#[test]
fn a_worker_that_compiled_enough_is_replaced_when_idle_with_nothing_waiting() {
    let mut s = booted(Config { recycle_after: Some(2), ..config(Supersede::Cancel, Spare::None) });
    let (a, _) = s.run(20, req("a"));
    s.message(30, 1, FromWorker::Compiled { run_id: a, ok: true, cached: false });
    let out = s.message(40, 1, result(a));
    assert!(terminated(&out).is_empty(), "one compile is not enough");
    let (b, _) = s.run(50, req("b"));
    s.message(60, 1, FromWorker::Compiled { run_id: b, ok: true, cached: false });
    // A run waits when b finishes: it goes to the same worker first.
    let (c, _) = s.run(70, req("c"));
    let out = s.message(80, 1, result(b));
    assert_eq!(posted_runs(&out), vec![(1, c)]);
    assert!(terminated(&out).is_empty());
    // c only ran the harness (no compile); now the worker is idle and nothing
    // waits. Its replacement boots first.
    let out = s.message(90, 1, result(c));
    assert_eq!(spawned(&out), vec![2]);
    assert!(terminated(&out).is_empty());
    let out = s.message(900, 2, ready());
    assert_eq!(terminated(&out), vec![1]);
    let (d, out) = s.run(1000, req("d"));
    assert_eq!(posted_runs(&out), vec![(2, d)]);
}

fn replacement_failed(out: &[Command]) -> Vec<String> {
    out.iter()
        .filter_map(|c| match c {
            Command::ReplacementFailed { reason } => Some(reason.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_recycle_switches_only_once_the_replacement_is_ready() {
    // A tab left open across a deploy: the page's worker and build URLs are
    // gone, so the replacement may never load. The worker that works stays
    // until the one that replaces it has booted.
    let mut s = booted(Config { recycle_after_runs: Some(1), ..config(Supersede::Cancel, Spare::None) });
    let (a, _) = s.run(20, req("a"));
    let out = s.message(30, 1, result(a));
    assert_eq!(spawned(&out), vec![2]);
    assert!(terminated(&out).is_empty(), "the old worker is kept while the new one boots");
    assert_eq!(s.status(), Status::Idle);
    // Runs go on to the old worker meanwhile.
    let (b, out) = s.run(40, req("b"));
    assert_eq!(posted_runs(&out), vec![(1, b)]);
    // Ready while the old one runs: the switch waits for it to be idle.
    assert!(terminated(&s.message(50, 2, ready())).is_empty());
    let out = s.message(60, 1, result(b));
    assert_eq!(finished(&out).len(), 1);
    assert_eq!(terminated(&out), vec![1]);
    assert_eq!(s.workers(), vec![2]);
    let (c, out) = s.run(70, req("c"));
    assert_eq!(posted_runs(&out), vec![(2, c)], "no boot to wait for");
}

#[test]
fn a_replacement_that_fails_to_load_keeps_the_worker_and_stops_recycling() {
    let mut s = booted(Config { recycle_after_runs: Some(1), ..config(Supersede::Cancel, Spare::None) });
    let (a, _) = s.run(20, req("a"));
    assert_eq!(spawned(&s.message(30, 1, result(a))), vec![2]);
    let out = s.worker_error(40, 2, CrashKind::Load, "worker error: the worker script did not load".into());
    assert_eq!(replacement_failed(&out), vec!["worker error: the worker script did not load".to_owned()]);
    assert_eq!(terminated(&out), vec![2]);
    assert!(finished(&out).is_empty());
    assert_eq!(s.workers(), vec![1]);
    assert_eq!(s.status(), Status::Idle);
    assert_eq!(s.next_wakeup(), None, "no retry is scheduled");
    // The next runs are ordinary runs on the old worker, which is no longer
    // recycled.
    for t in [100, 200] {
        let (r, out) = s.run(t, req("b"));
        assert_eq!(posted_runs(&out), vec![(1, r)]);
        let out = s.message(t + 10, 1, result(r));
        assert!(matches!(&finished(&out)[..], [(_, Answer::Done { .. })]));
        assert!(spawned(&out).is_empty() && terminated(&out).is_empty());
    }
    // A crash still needs a new worker; the notice isn't sent again.
    let (c, _) = s.run(300, req("c"));
    let out = s.message(310, 1, FromWorker::Crash { kind: CrashKind::Trap, reason: "x".into() });
    assert!(matches!(&finished(&out)[..], [(r, Answer::Crashed { .. })] if *r == c));
    assert_eq!(spawned(&out), vec![3]);
    assert!(replacement_failed(&s.worker_error(320, 3, CrashKind::Load, "404".into())).is_empty());
}

#[test]
fn a_replacement_that_times_out_is_retried_after_the_next_run() {
    // Only a load failure says the files are gone; a slow boot may not.
    let mut s = booted(Config { recycle_after_runs: Some(1), ..config(Supersede::Cancel, Spare::None) });
    let (a, _) = s.run(20, req("a"));
    assert_eq!(spawned(&s.message(30, 1, result(a))), vec![2]);
    let out = s.tick(30 + 60_000);
    assert_eq!(terminated(&out), vec![2]);
    assert!(replacement_failed(&out).is_empty());
    let (b, _) = s.run(70_000, req("b"));
    assert_eq!(spawned(&s.message(70_010, 1, result(b))), vec![3]);
}

#[test]
fn a_compile_that_fails_through_a_cancel_answers_with_its_errors() {
    // The worker has already said compiled(false), so the client won't run
    // that module again until it is edited: a bare Cancelled or TimedOut
    // would leave the user with no errors to look at.
    let failed = |run| FromWorker::Result {
        run_id: run,
        outcome: Outcome::Compile { diagnostics: vec![], output: vec!["boom".into()] },
        timings: serde_json::Map::new(),
    };
    let errors = Answer::Done {
        outcome: Outcome::Compile { diagnostics: vec![], output: vec!["boom".into()] },
        timings: serde_json::Map::new(),
    };
    let mut s = booted(config(Supersede::Cancel, Spare::None));
    // The user's cancel.
    let (a, _) = s.run(20, req("broken"));
    assert_eq!(posted_cancels(&s.cancel(100, a)), vec![(1, a)]);
    assert_eq!(finished(&s.message(200, 1, failed(a))), vec![(a, errors.clone())]);
    // A timeout's.
    let (b, _) = s.run(300, req("broken"));
    assert_eq!(posted_cancels(&s.tick(5_300)), vec![(1, b)]);
    assert_eq!(finished(&s.message(5_400, 1, failed(b))), vec![(b, errors)]);
    // A superseded run's errors are for a state the user has left.
    let (c, _) = s.run(6_000, req("broken"));
    let (_, out) = s.run(6_100, req("fixed"));
    assert_eq!(posted_cancels(&out), vec![(1, c)]);
    assert_eq!(finished(&s.message(6_200, 1, failed(c))), vec![(c, Answer::Superseded)]);
}
