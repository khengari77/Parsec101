//! When the run in flight is ended early because the editors hold a newer
//! state that is due to run: the rule `runtime.rs` adds on top of
//! `edit-timing`. Pure, so `cargo test -p ui` checks it natively.

/// A run in the harness for longer than this while a newer state waits is
/// cancelled. The worker keeps its module through a cancel, so this is about
/// not throwing away a run that was nearly done. Phase 0's harness ran the
/// gallery grammars in 0.3 to 0.7 s, the slow laptop in 3 to 6 s at worst.
pub const SUPERSEDE_AFTER_MS: f64 = 3_000.0;

/// How long a run may take in a booted worker, compile included (the boot
/// isn't counted: the supervisor starts the clock when it sends the run).
///
/// Phase 0 measured a warm JSON compile and run at 1.2 to 2 s in Chrome for
/// Testing. The flatpak Chrome on the dev laptop, with other builds running,
/// was much slower (UI clock, dev server, 2026-12-21): the first JSON run
/// after boot took 10.3 s (compile 1.6 s, harness 8.7 s for the five
/// examples), later ones 3 to 6 s, and MicroHs gets about 14 ms slower per
/// compile until the worker is recycled after 20. The worker client's 5 s
/// default would kill legitimate runs, and a killed run never shows a
/// result. A looping parser rarely waits for it: an edit cancels a long run
/// after [`SUPERSEDE_AFTER_MS`], and the status bar has a Cancel button.
pub const RUN_TIMEOUT_MS: u64 = 20_000;

/// A compile still going after [`RecentCompiles::terminate_limit`], for a
/// module the user has since edited, is terminated with its worker: Ctrl-C
/// would wait for it (the worker sends Ctrl-C only to the user's code), and a
/// compile can loop (MicroHs's instance resolution has no depth limit, see
/// `real.cjs`). Terminating costs a boot (about 1 s, 5 s on the slow laptop)
/// and a cold compile, so it is kept for compiles well past any normal one on
/// this machine: `TERMINATE_FACTOR` × the slowest recent one.
pub const TERMINATE_FACTOR: f64 = 2.0;

/// The most that terminated compiles raise the terminate limit to, half of
/// [`RUN_TIMEOUT_MS`], and the limit before any compile has finished. A
/// terminated compile counts as one that took as long as it ran, so on a
/// machine slower than the limit a terminate doubles it and a cold compile
/// isn't killed over and over while the user types. But a looping compile is
/// terminated too, and without a cap two of them would push the limit past
/// the run timeout, and an edit would no longer end a looping compile.
/// Finished compiles aren't capped: they are what this machine takes, and a
/// loop never finishes. Before one has finished nothing says how slow the
/// machine is, so the limit is this cap: a cold first compile on a slow or
/// loaded machine isn't killed for an edit made while it runs.
pub const TERMINATE_CAP_MS: f64 = (RUN_TIMEOUT_MS / 2) as f64;

/// The last few compiles, finished or terminated, for the terminate limit:
/// recent ones, so a loop early in the session doesn't raise it for good.
/// A skipped import (the worker already held the module) isn't a compile and
/// isn't recorded, or a few example-only runs would push the real ones out.
#[derive(Clone, Debug, Default)]
pub struct RecentCompiles {
    /// How long each took, and whether it was terminated.
    times: std::collections::VecDeque<(f64, bool)>,
}

impl RecentCompiles {
    /// How many are kept.
    pub const KEPT: usize = 4;

    /// A compile that finished (compiled or failed) after `ms`.
    pub fn record(&mut self, ms: f64) {
        self.push(ms, false);
    }

    /// A compile that was terminated after `ms`, and so took at least that.
    pub fn record_terminated(&mut self, ms: f64) {
        self.push(ms, true);
    }

    fn push(&mut self, ms: f64, terminated: bool) {
        if self.times.len() == Self::KEPT {
            self.times.pop_front();
        }
        self.times.push_back((ms, terminated));
    }

    /// The slowest recent compile that ended this way, if there is one.
    fn slowest(&self, terminated: bool) -> Option<f64> {
        self.times.iter().filter(|t| t.1 == terminated).map(|t| t.0).reduce(f64::max)
    }

    /// How long a compile may run, for a module the user has since edited,
    /// before it is terminated ([`TERMINATE_FACTOR`], [`TERMINATE_CAP_MS`]).
    pub fn terminate_limit(&self) -> f64 {
        let finished =
            self.slowest(false).map_or(TERMINATE_CAP_MS, |ms| SUPERSEDE_AFTER_MS.max(TERMINATE_FACTOR * ms));
        let terminated = self.slowest(true).map_or(0.0, |ms| (TERMINATE_FACTOR * ms).min(TERMINATE_CAP_MS));
        finished.max(terminated)
    }
}

/// What the UI knows of the run in flight.
#[derive(Clone, Copy, Debug)]
pub struct InFlight {
    /// The run's module (the scheduler's snapshot key).
    pub source: u64,
    /// When the worker took it.
    pub sent: Option<f64>,
    /// When the worker said the module compiled, or that it already had it:
    /// the worker says one or the other before every harness run, so until
    /// then the run is importing, whatever the scheduler predicted.
    pub compiled: Option<f64>,
    /// A cancel was sent for it.
    pub cancelling: bool,
    /// Its worker is being terminated.
    pub terminating: bool,
    /// How long a compile may take before it is terminated, in ms
    /// ([`RecentCompiles::terminate_limit`]).
    pub terminate_after: f64,
}

/// What to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Leave,
    /// Ctrl-C, keeping the worker.
    Cancel,
    /// Terminate its worker.
    Terminate,
}

/// The decision, called while a newer state with module `newer_source` is
/// due. `booting`: the client is still booting a worker, so the run hasn't
/// started and cancelling it costs nothing.
pub fn decide(f: &InFlight, newer_source: u64, booting: bool, now: f64) -> Act {
    if f.terminating {
        return Act::Leave;
    }
    if booting {
        // Not sent yet, or sent to a worker that is booting: nothing ran.
        return if f.cancelling { Act::Leave } else { Act::Cancel };
    }
    let past = |t: Option<f64>, limit: f64| t.is_some_and(|t| now - t > limit);
    if f.compiled.is_none() {
        if f.source != newer_source && past(f.sent, f.terminate_after) {
            return Act::Terminate;
        }
        return Act::Leave;
    }
    if !f.cancelling && past(f.compiled, SUPERSEDE_AFTER_MS) { Act::Cancel } else { Act::Leave }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u64 = 1;
    const B: u64 = 2;

    fn importing(source: u64, sent: f64) -> InFlight {
        InFlight {
            source,
            sent: Some(sent),
            compiled: None,
            cancelling: false,
            terminating: false,
            terminate_after: after(&[1_000.0]),
        }
    }

    /// The terminate limit after these finished compiles.
    fn after(finished: &[f64]) -> f64 {
        let mut seen = RecentCompiles::default();
        finished.iter().for_each(|ms| seen.record(*ms));
        seen.terminate_limit()
    }

    #[test]
    fn a_long_compile_for_an_edited_module_is_terminated() {
        let f = importing(A, 1_000.0);
        assert_eq!(decide(&f, B, false, 1_000.0 + SUPERSEDE_AFTER_MS), Act::Leave);
        assert_eq!(decide(&f, B, false, 1_001.0 + SUPERSEDE_AFTER_MS), Act::Terminate);
        // Also after a cancel, which would wait for the compile.
        let f = InFlight { cancelling: true, ..f };
        assert_eq!(decide(&f, B, false, 9_000.0), Act::Terminate);
        let f = InFlight { terminating: true, ..f };
        assert_eq!(decide(&f, B, false, 9_000.0), Act::Leave, "once");
    }

    #[test]
    fn the_terminate_limit_follows_the_slowest_compile_seen() {
        // A machine where a normal compile takes 4 s: a 5 s compile is left
        // to finish, one past 8 s is terminated.
        let f = InFlight { terminate_after: after(&[4_000.0]), ..importing(A, 1_000.0) };
        assert_eq!(decide(&f, B, false, 6_000.0), Act::Leave);
        assert_eq!(decide(&f, B, false, 9_000.0), Act::Leave);
        assert_eq!(decide(&f, B, false, 9_001.0), Act::Terminate);
    }

    #[test]
    fn a_first_compile_is_not_terminated_before_the_cap() {
        // A fresh session on a slow machine: nothing has compiled yet, and
        // the first compile takes 6 s.
        let f = InFlight { terminate_after: after(&[]), ..importing(A, 1_000.0) };
        assert_eq!(decide(&f, B, false, 7_000.0), Act::Leave);
        assert_eq!(decide(&f, B, false, 1_000.0 + TERMINATE_CAP_MS), Act::Leave);
        assert_eq!(decide(&f, B, false, 1_001.0 + TERMINATE_CAP_MS), Act::Terminate, "a loop still ends");
    }

    #[test]
    fn a_finished_compile_raises_the_limit_past_the_cap() {
        // A machine where a compile takes 12 s: the next one is left to
        // finish, however the user types.
        let f = InFlight { terminate_after: after(&[12_000.0]), ..importing(A, 1_000.0) };
        assert_eq!(decide(&f, B, false, 1_001.0 + TERMINATE_CAP_MS), Act::Leave);
        assert_eq!(decide(&f, B, false, 13_001.0), Act::Leave);
        assert_eq!(decide(&f, B, false, 25_001.0), Act::Terminate);
    }

    #[test]
    fn a_compile_slower_than_the_limit_finishes_however_the_user_types() {
        // A slow machine: a warm compile took 1 s, but the cold one after a
        // recycle takes 5 s. The user edits the module every 100 ms. Each
        // terminate must raise the limit, or no compile would ever finish.
        const COMPILE: f64 = 5_000.0;
        let mut seen = RecentCompiles::default();
        seen.record(1_000.0);
        let mut terminates = 0;
        let mut sent = 0.0;
        loop {
            let f = InFlight { terminate_after: seen.terminate_limit(), ..importing(A, sent) };
            let killed = (1..)
                .map(|i| sent + 100.0 * f64::from(i))
                .take_while(|now| now - sent < COMPILE)
                .find(|now| decide(&f, B, false, *now) == Act::Terminate);
            let Some(now) = killed else { break };
            terminates += 1;
            assert!(terminates <= 2, "{terminates} terminates and still no compile");
            seen.record_terminated(now - sent);
            sent = now + 1_000.0;
        }
        assert_eq!(terminates, 1);
    }

    #[test]
    fn looping_compiles_raise_the_limit_only_to_the_cap() {
        // Looping modules, each terminated: without a cap the limit would
        // pass the run timeout, and an edit would never end a looping
        // compile. With no finished compile, and after a fast one.
        for finished in [&[][..], &[1_200.0]] {
            let mut seen = RecentCompiles::default();
            finished.iter().for_each(|ms| seen.record(*ms));
            for _ in 0..RecentCompiles::KEPT {
                let limit = seen.terminate_limit();
                assert!(limit <= TERMINATE_CAP_MS, "{limit}");
                seen.record_terminated(limit + 100.0);
            }
            let f = InFlight { terminate_after: seen.terminate_limit(), ..importing(A, 1_000.0) };
            assert_eq!(decide(&f, B, false, 1_000.0 + TERMINATE_CAP_MS), Act::Leave);
            assert_eq!(decide(&f, B, false, 1_001.0 + TERMINATE_CAP_MS), Act::Terminate);
        }
        assert!(TERMINATE_CAP_MS * 2.0 <= RUN_TIMEOUT_MS as f64);
    }

    #[test]
    fn old_compiles_are_forgotten() {
        let mut seen = RecentCompiles::default();
        assert_eq!(seen.terminate_limit(), TERMINATE_CAP_MS);
        seen.record(1_200.0);
        seen.record_terminated(6_000.0);
        seen.record(7_000.0);
        assert_eq!(seen.terminate_limit(), 14_000.0);
        // Four normal compiles later the slow ones no longer count.
        for _ in 0..4 {
            seen.record(1_200.0);
        }
        assert_eq!(seen.terminate_limit(), SUPERSEDE_AFTER_MS);
    }

    #[test]
    fn a_long_compile_for_the_same_module_is_left_to_finish() {
        // Only the test strings changed: the compile is still wanted.
        let f = importing(A, 1_000.0);
        assert_eq!(decide(&f, A, false, 20_000.0), Act::Leave);
    }

    #[test]
    fn a_run_is_importing_until_the_worker_says_otherwise() {
        // The scheduler may have predicted an examples-only run that turned
        // out to compile (a new worker), or the reverse: what counts is the
        // worker's compiled message. Ctrl-C during the import would wait.
        let f = importing(A, 1_000.0);
        assert_eq!(decide(&f, A, false, 1_001.0 + SUPERSEDE_AFTER_MS), Act::Leave);
        let f = InFlight { compiled: Some(1_010.0), ..f };
        assert_eq!(decide(&f, A, false, 1_011.0 + SUPERSEDE_AFTER_MS), Act::Cancel);
    }

    #[test]
    fn a_long_harness_is_cancelled_and_a_short_one_left() {
        let f = InFlight { compiled: Some(2_000.0), ..importing(A, 1_000.0) };
        assert_eq!(decide(&f, B, false, 2_000.0 + SUPERSEDE_AFTER_MS), Act::Leave);
        assert_eq!(decide(&f, B, false, 2_001.0 + SUPERSEDE_AFTER_MS), Act::Cancel);
        assert_eq!(decide(&InFlight { cancelling: true, ..f }, B, false, 9_000.0), Act::Leave);
    }

    #[test]
    fn a_run_waiting_for_a_boot_is_cancelled_at_once() {
        let f = InFlight { sent: None, ..importing(A, 0.0) };
        assert_eq!(decide(&f, A, true, 10.0), Act::Cancel);
        assert_eq!(decide(&f, B, true, 10.0), Act::Cancel);
        assert_eq!(decide(&InFlight { cancelling: true, ..f }, B, true, 10.0), Act::Leave);
    }
}
