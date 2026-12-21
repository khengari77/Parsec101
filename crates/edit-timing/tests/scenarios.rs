//! Fixed scenarios with the default timing: the behaviour described in
//! `docs/edit-timing.md`, one case at a time.

use edit_timing::*;

const A: u64 = 1;
const B: u64 = 2;
const C: u64 = 3;

fn snap(source: u64, examples: u64) -> Snapshot {
    Snapshot { source, examples }
}

/// A scheduler whose initial run of (A, A) has finished and produced
/// results at t = 1000.
fn settled() -> Scheduler {
    let mut s = Scheduler::new(Timing::default(), snap(A, A), SyntaxHint::Clean);
    let r = s.poll(0).expect("first run starts at once");
    assert_eq!(r.kind, RunKind::Compile);
    s.compiled(r.id, true);
    s.finished(r.id, Outcome::Ran);
    assert_eq!(s.poll(1000), None);
    s
}

#[test]
fn first_run_starts_on_load() {
    let mut s = Scheduler::new(Timing::default(), snap(A, A), SyntaxHint::Unknown);
    assert_eq!(s.next_wakeup(), Some(0));
    let r = s.poll(5).unwrap();
    assert_eq!(r, StartRun { id: 1, snapshot: snap(A, A), kind: RunKind::Compile });
    assert!(s.view().running);
}

#[test]
fn test_string_edit_runs_after_200_ms() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    assert_eq!(s.next_wakeup(), Some(2200));
    assert_eq!(s.poll(2199), None);
    let r = s.poll(2200).unwrap();
    assert_eq!(r.kind, RunKind::ExamplesOnly);
    assert_eq!(r.snapshot, snap(A, B));
}

#[test]
fn clean_code_edit_runs_after_300_ms() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    assert_eq!(s.next_wakeup(), Some(2300));
    assert_eq!(s.poll(2299), None);
    assert_eq!(s.poll(2300).unwrap().kind, RunKind::Compile);
}

#[test]
fn broken_code_edit_runs_after_1500_ms() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    assert_eq!(s.next_wakeup(), Some(3500));
    assert_eq!(s.poll(3499), None);
    assert!(s.poll(3500).is_some(), "runs anyway, so MicroHs reports the error");
}

#[test]
fn unknown_syntax_waits_700_ms_and_a_late_answer_shortens_it() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Unknown });
    assert_eq!(s.next_wakeup(), Some(2700));
    s.set_syntax(B, SyntaxHint::Clean);
    assert_eq!(s.next_wakeup(), Some(2300), "doesn't restart the pause");
    s.set_syntax(C, SyntaxHint::Errors);
    assert_eq!(s.next_wakeup(), Some(2300), "an answer for older code is ignored");
}

#[test]
fn typing_holds_the_run_off() {
    let mut s = settled();
    for i in 0..10 {
        let t = 2000 + i * 150;
        s.edit(t, Edit::Examples { key: 10 + i });
        assert_eq!(s.poll(t), None);
    }
    assert_eq!(s.next_wakeup(), Some(2000 + 9 * 150 + 200));
}

#[test]
fn test_string_edit_after_a_code_edit_still_compiles() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    s.edit(2100, Edit::Examples { key: B });
    assert_eq!(s.next_wakeup(), Some(3600), "the module still needs compiling");
}

#[test]
fn edits_during_a_run_wait_for_it_and_run_once() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    s.edit(2300, Edit::Examples { key: C });
    s.edit(2350, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    assert_eq!(s.next_wakeup(), None, "busy");
    assert_eq!(s.poll(3000), None);
    s.finished(r.id, Outcome::Ran);
    let next = s.poll(3000).unwrap();
    assert_eq!(next.snapshot, snap(B, C));
    assert_eq!(s.poll(3000), None);
}

#[test]
fn a_run_finishing_early_waits_for_the_pause() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    s.edit(2400, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    s.finished(r.id, Outcome::Ran);
    assert_eq!(s.poll(2500), None);
    assert_eq!(s.next_wakeup(), Some(2700));
}

#[test]
fn undo_cancels_the_pending_run() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    s.edit(2100, Edit::Source { key: A, syntax: SyntaxHint::Clean });
    assert_eq!(s.next_wakeup(), None);
    assert_eq!(s.poll(5000), None);
    assert!(!s.view().pending);
}

#[test]
fn run_button_reruns_at_once_even_if_nothing_changed() {
    let mut s = settled();
    s.run_now();
    let r = s.poll(1500).unwrap();
    assert_eq!(r.kind, RunKind::ExamplesOnly);
    s.run_now();
    assert_eq!(s.poll(1500), None, "waits for the worker");
    s.finished(r.id, Outcome::Ran);
    assert!(s.poll(1600).is_some());
}

#[test]
fn run_button_skips_the_pause() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    s.run_now();
    assert!(s.poll(2001).is_some());
}

#[test]
fn last_good_result_stays_and_goes_stale() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let v = s.view();
    assert_eq!(v.results.map(|r| r.stale), Some(true));
    assert!(v.pending);
    let r = s.poll(2200).unwrap();
    s.finished(r.id, Outcome::Ran);
    let v = s.view();
    assert_eq!(v.results.map(|r| (r.id, r.stale)), Some((r.id, false)));
}

#[test]
fn errors_for_code_already_changed_are_dropped() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    let r = s.poll(3500).unwrap();
    s.edit(3600, Edit::Source { key: C, syntax: SyntaxHint::Errors });
    s.finished(r.id, Outcome::CompileError);
    let v = s.view();
    assert_eq!(v.problem, None);
    assert_eq!(v.results.map(|r| r.id), Some(1), "the first result stays, dimmed");
}

#[test]
fn errors_for_the_current_code_show_and_results_stay() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    let r = s.poll(2300).unwrap();
    s.finished(r.id, Outcome::CompileError);
    let v = s.view();
    assert_eq!(v.problem.map(|p| (p.id, p.outcome, p.stale)), Some((r.id, Outcome::CompileError, false)));
    assert_eq!(v.results.map(|r| (r.id, r.stale)), Some((1, true)));
    assert_eq!(v.type_check, TypeCheck::Failed);
}

#[test]
fn a_superseded_success_is_still_shown() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    s.edit(2300, Edit::Examples { key: C });
    s.finished(r.id, Outcome::Ran);
    let v = s.view();
    assert_eq!(v.results.map(|x| (x.id, x.stale)), Some((r.id, true)));
}

#[test]
fn type_check_verdict_comes_early_and_follows_the_module() {
    let mut s = settled();
    assert_eq!(s.view().type_check, TypeCheck::Ok);
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    assert_eq!(s.view().type_check, TypeCheck::Unknown);
    let r = s.poll(2300).unwrap();
    assert_eq!(s.view().type_check, TypeCheck::Checking);
    s.compiled(r.id, true);
    assert_eq!(s.view().type_check, TypeCheck::Ok, "before the harness has run");
    assert!(s.view().running);
    s.finished(r.id, Outcome::RuntimeError);
    assert_eq!(s.view().type_check, TypeCheck::Ok);
    s.edit(3000, Edit::Source { key: A, syntax: SyntaxHint::Clean });
    assert_eq!(s.view().type_check, TypeCheck::Ok, "A was checked earlier");
}

#[test]
fn after_a_crash_the_next_run_compiles() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    s.finished(r.id, Outcome::Crash);
    assert_eq!(s.view().problem.map(|p| p.outcome), Some(Outcome::Crash));
    assert_eq!(s.poll(9000), None, "a crash isn't retried by itself");
    s.edit(10_000, Edit::Examples { key: C });
    assert_eq!(s.next_wakeup(), Some(10_300), "the new worker has nothing compiled");
    assert_eq!(s.poll(10_300).unwrap().kind, RunKind::Compile);
}

#[test]
fn after_a_cancel_a_test_string_edit_runs_without_a_compile() {
    // The worker keeps its module through a cancel, so the next test-string
    // edit is an examples-only run after the short pause, not a compile
    // after the code pause.
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    s.finished(r.id, Outcome::Cancelled);
    assert_eq!(s.view().problem.map(|p| p.outcome), Some(Outcome::Cancelled));
    assert_eq!(s.poll(9000), None, "a cancel isn't retried by itself");
    s.edit(10_000, Edit::Examples { key: C });
    assert_eq!(s.next_wakeup(), Some(10_200));
    assert_eq!(s.poll(10_200).unwrap().kind, RunKind::ExamplesOnly);
}

#[test]
fn after_a_cancel_during_the_compile_a_test_string_edit_runs_without_a_compile() {
    // The cancel comes while the module compiles: the worker finishes the
    // import, keeps the module and says so before its cancelled answer.
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    let r = s.poll(2700).unwrap();
    assert_eq!(r.kind, RunKind::Compile);
    s.compiled(r.id, true);
    s.finished(r.id, Outcome::Cancelled);
    s.edit(10_000, Edit::Examples { key: C });
    assert_eq!(s.next_wakeup(), Some(10_200));
    assert_eq!(s.poll(10_200).unwrap().kind, RunKind::ExamplesOnly);
}

#[test]
fn reports_for_other_runs_are_ignored() {
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    s.finished(r.id + 7, Outcome::Ran);
    s.compiled(r.id - 1, false);
    assert!(s.view().running);
    assert_eq!(s.view().type_check, TypeCheck::Ok);
}

#[test]
fn timing_can_change_at_any_time() {
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    s.set_timing(Timing { code_errors: 2000, ..Timing::default() });
    assert_eq!(s.next_wakeup(), Some(4000));
}

#[test]
fn a_held_back_error_shows_after_undo() {
    // Found by the property test: the error for code the user left was held
    // back, and undoing to that code showed nothing, since it doesn't rerun.
    let mut s = settled();
    s.edit(2000, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    let r = s.poll(3500).unwrap();
    s.edit(3600, Edit::Source { key: C, syntax: SyntaxHint::Errors });
    s.finished(r.id, Outcome::CompileError);
    assert_eq!(s.view().problem, None);
    s.edit(3700, Edit::Source { key: B, syntax: SyntaxHint::Errors });
    assert_eq!(s.poll(9000), None, "B already ran");
    assert_eq!(s.view().problem.map(|p| (p.id, p.stale)), Some((r.id, false)));
}

#[test]
fn run_pressed_then_more_typing_waits_for_the_pause() {
    // Review B of PR 16: the press applied to whatever the editors held when
    // the worker came free, so half-typed code ran with no pause.
    let mut s = settled();
    s.edit(1000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    let r = s.poll(1300).unwrap();
    s.run_now();
    s.edit(1310, Edit::Source { key: C, syntax: SyntaxHint::Errors });
    s.compiled(r.id, true);
    s.finished(r.id, Outcome::Ran);
    assert_eq!(s.poll(1320), None);
    assert_eq!(s.next_wakeup(), Some(1310 + 1500));
}

#[test]
fn run_pressed_on_a_state_survives_an_edit_back_to_it() {
    let mut s = settled();
    s.run_now();
    s.edit(1000, Edit::Examples { key: B });
    s.edit(1010, Edit::Examples { key: A });
    assert_eq!(s.next_wakeup(), None, "the edit to B cancelled the press");
}

#[test]
fn a_compile_error_shows_when_only_the_test_strings_changed() {
    // Review B of PR 16: the error was hidden because the test strings had
    // changed during the run, though it depends only on the module.
    let mut s = settled();
    s.edit(1000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    let r = s.poll(1300).unwrap();
    s.edit(1350, Edit::Examples { key: B });
    s.compiled(r.id, false);
    s.finished(r.id, Outcome::CompileError);
    let v = s.view();
    assert_eq!(v.type_check, TypeCheck::Failed);
    assert_eq!(v.problem.map(|p| (p.id, p.stale)), Some((r.id, false)));
}

#[test]
fn a_rejected_module_is_not_recompiled_for_test_string_edits() {
    let mut s = settled();
    s.edit(1000, Edit::Source { key: B, syntax: SyntaxHint::Clean });
    let r = s.poll(1300).unwrap();
    s.finished(r.id, Outcome::CompileError);
    for (i, k) in [B, C, A, B].into_iter().enumerate() {
        let t = 2000 + 1000 * i as Millis;
        s.edit(t, Edit::Examples { key: k });
        assert_eq!(s.poll(t + 5000), None, "test-string edit {i} recompiled B");
        let v = s.view();
        assert!(!v.pending);
        assert_eq!(v.problem.map(|p| (p.id, p.stale)), Some((r.id, false)));
    }
    s.run_now();
    assert_eq!(s.poll(7000).map(|r| r.kind), Some(RunKind::Compile), "Run still reruns it");
}

#[test]
fn an_examples_only_run_that_fails_to_compile_records_the_verdict() {
    // The worker lost its module without the scheduler knowing.
    let mut s = settled();
    s.edit(2000, Edit::Examples { key: B });
    let r = s.poll(2200).unwrap();
    assert_eq!(r.kind, RunKind::ExamplesOnly);
    s.finished(r.id, Outcome::CompileError);
    let v = s.view();
    assert_eq!(v.type_check, TypeCheck::Failed);
    assert_eq!(v.problem.map(|p| (p.id, p.outcome, p.stale)), Some((r.id, Outcome::CompileError, false)));
    assert!(s.needs_compile(), "the next run compiles");
}

#[test]
fn verdicts_past_the_limit_are_forgotten() {
    let mut s = settled();
    let mut t = 1000;
    for k in 10..10 + VERDICTS_KEPT as u64 {
        s.edit(t, Edit::Source { key: k, syntax: SyntaxHint::Clean });
        let r = s.poll(t + 300).unwrap();
        s.compiled(r.id, true);
        s.finished(r.id, Outcome::Ran);
        t += 1000;
    }
    s.edit(t, Edit::Source { key: A, syntax: SyntaxHint::Clean });
    assert_eq!(s.view().type_check, TypeCheck::Unknown, "A's verdict was the oldest of 33");
    s.edit(t + 10, Edit::Source { key: 10 + VERDICTS_KEPT as u64 - 1, syntax: SyntaxHint::Clean });
    assert_eq!(s.view().type_check, TypeCheck::Ok);
}
