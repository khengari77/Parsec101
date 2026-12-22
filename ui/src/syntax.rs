//! What the parse check (`crates/parse-check`, tree-sitter-haskell) tells the
//! scheduler about a code edit: 300 ms when the module parses, 1.5 s when it
//! doesn't, 700 ms while the check hasn't loaded (docs/edit-timing.md). The
//! check lives in its own wasm module, loaded after the worker's first answer
//! (`parsecheck.rs`); this part is pure, so `cargo test -p ui` checks it
//! natively against the real scheduler and the real check.

use edit_timing::{Edit, Millis, Scheduler, SyntaxHint};

/// The parse check's answer as the scheduler's hint. `None` means it hasn't
/// loaded, or failed: the pause is then the 700 ms it always was.
pub fn hint(parses: Option<bool>) -> SyntaxHint {
    match parses {
        Some(true) => SyntaxHint::Clean,
        Some(false) => SyntaxHint::Errors,
        None => SyntaxHint::Unknown,
    }
}

/// Tells the scheduler about the module in the editor, whose key is `key`.
/// A new module is an edit, which restarts the pause. The parse check's
/// answer for it comes with the edit, or, if the check hadn't loaded then,
/// later, without restarting the pause. `parses` is called only when its
/// answer is used.
pub fn tell_source(sched: &mut Scheduler, now: Millis, key: u64, parses: impl FnOnce() -> Option<bool>) {
    if key != sched.current().source {
        sched.edit(now, Edit::Source { key, syntax: hint(parses()) });
    } else if sched.view().syntax == SyntaxHint::Unknown {
        sched.set_syntax(key, hint(parses()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use edit_timing::{Outcome, RunKind, Snapshot, Timing};
    use parse_check::Checker;
    use std::hash::{DefaultHasher, Hash, Hasher};

    const JSON: &str = include_str!("../../spike/grammars/json/UserParser.hs");

    fn key(src: &str) -> u64 {
        let mut h = DefaultHasher::new();
        src.hash(&mut h);
        h.finish()
    }

    /// A scheduler whose first run (the page load) compiled `src` and ran.
    fn loaded(src: &str) -> Scheduler {
        let mut s = Scheduler::new(
            Timing::default(),
            Snapshot { source: key(src), examples: 1 },
            SyntaxHint::Unknown,
        );
        let run = s.poll(0).expect("the page load runs at once");
        s.finished(run.id, Outcome::Ran);
        s
    }

    /// The first time after `from` at which a poll starts a run, and its kind.
    fn starts(s: &mut Scheduler, from: Millis) -> (Millis, RunKind) {
        (from..from + 10_000).find_map(|t| s.poll(t).map(|r| (t, r.kind))).expect("a run starts")
    }

    /// Edits `before` into `after` at time 1000, with the real check (if
    /// loaded), and says when the run starts.
    fn edit(before: &str, after: &str, check: Option<&mut Checker>) -> (Millis, RunKind) {
        let mut s = loaded(before);
        let parses = check.map(|c| c.check(after).is_clean());
        tell_source(&mut s, 1000, key(after), || parses);
        starts(&mut s, 1000)
    }

    #[test]
    fn before_the_check_loads_a_code_edit_waits_700_ms() {
        let after = format!("{JSON}\nbroken = (1\n");
        assert_eq!(edit(JSON, &after, None), (1700, RunKind::Compile));
    }

    #[test]
    fn a_code_edit_that_parses_runs_after_300_ms() {
        let after = format!("-- a comment\n{JSON}");
        assert_eq!(edit(JSON, &after, Some(&mut Checker::new())), (1300, RunKind::Compile));
    }

    #[test]
    fn a_code_edit_that_does_not_parse_runs_after_1500_ms_and_still_compiles() {
        // The smoke test's syntax error (ui/e2e/smoke.cjs): MicroHs's own
        // error still appears, 1.5 s after the edit.
        let after = format!("{JSON}\nbroken = = 1\n");
        assert_eq!(edit(JSON, &after, Some(&mut Checker::new())), (2500, RunKind::Compile));
    }

    #[test]
    fn a_false_alarm_only_costs_the_longer_pause() {
        // Valid Haskell that tree-sitter-haskell reads as a quasiquote
        // (crates/parse-check/tests/corpus.rs): it still compiles, 1.5 s
        // after the edit.
        let after = format!("{JSON}\nevens xs = [x|x<-xs, even x]\n");
        let mut check = Checker::new();
        assert!(!check.check(&after).is_clean(), "now parses: pick another false alarm");
        assert_eq!(edit(JSON, &after, Some(&mut check)), (2500, RunKind::Compile));
    }

    #[test]
    fn every_gallery_grammar_parses_so_its_edits_wait_300_ms() {
        // What the site ships (ui/scripts/stage-build.sh's fixtures, the
        // default grammar among them), with a comment typed at the top.
        let grammars = [
            include_str!("../../spike/grammars/date/UserParser.hs"),
            include_str!("../../spike/grammars/expr/UserParser.hs"),
            include_str!("../../spike/grammars/ints/UserParser.hs"),
            JSON,
            include_str!("../../parsec-traced/golden/grammars/capped/UserParser.hs"),
            include_str!("../../parsec-traced/golden/grammars/choice/UserParser.hs"),
            include_str!("../../parsec-traced/golden/grammars/throws/UserParser.hs"),
            include_str!("../../parsec-traced/golden/grammars/unicode/UserParser.hs"),
        ];
        let mut check = Checker::new();
        for g in grammars {
            let after = format!("-- mine\n{g}");
            assert_eq!(
                edit(g, &after, Some(&mut check)),
                (1300, RunKind::Compile),
                "{}",
                g.lines().next().unwrap_or("")
            );
        }
    }

    #[test]
    fn a_check_that_loads_late_sets_the_pending_pause_without_restarting_it() {
        for (after, due) in
            [(format!("-- a comment\n{JSON}"), 1300), (format!("{JSON}\nbroken = (1\n"), 2500)]
        {
            let mut s = loaded(JSON);
            tell_source(&mut s, 1000, key(&after), || None);
            assert_eq!(s.due_at(), Some(1700), "not loaded yet");
            // Loads at 1100: the next step asks again.
            let parses = Checker::new().check(&after).is_clean();
            tell_source(&mut s, 1100, key(&after), || Some(parses));
            assert_eq!(starts(&mut s, 1100), (due, RunKind::Compile));
        }
    }

    #[test]
    fn the_check_runs_only_for_a_new_module_or_an_unknown_answer() {
        let after = format!("-- a comment\n{JSON}");
        let mut s = loaded(JSON);
        let mut calls = 0;
        tell_source(&mut s, 1000, key(&after), || {
            calls += 1;
            Some(true)
        });
        tell_source(&mut s, 1050, key(&after), || {
            calls += 1;
            Some(true)
        });
        assert_eq!(calls, 1, "the same module with a known answer isn't checked again");
        assert_eq!(s.due_at(), Some(1300), "and its pause isn't restarted");
    }

    #[test]
    fn test_string_edits_keep_their_200_ms_even_when_the_module_does_not_parse() {
        // A false alarm that compiled: only the test strings change now.
        let src = format!("{JSON}\nevens xs = [x|x<-xs, even x]\n");
        let mut s = loaded(JSON);
        tell_source(&mut s, 1000, key(&src), || Some(false));
        let run = s.poll(2500).expect("runs after 1.5 s");
        s.finished(run.id, Outcome::Ran);
        s.edit(3000, Edit::Examples { key: 2 });
        tell_source(&mut s, 3000, key(&src), || panic!("the module didn't change"));
        assert_eq!(starts(&mut s, 3000), (3200, RunKind::ExamplesOnly));
    }
}
