//! When the run in flight is ended early because the editors hold a newer
//! state that is due to run: the rule `runtime.rs` adds on top of
//! `edit-timing`. Pure, so `cargo test -p ui` checks it natively.

/// A run in the harness for longer than this while a newer state waits is
/// cancelled. The worker keeps its module through a cancel, so this is about
/// not throwing away a run that was nearly done. Phase 0's harness ran the
/// gallery grammars in 0.3 to 0.7 s, the slow laptop in 3 to 6 s at worst.
pub const SUPERSEDE_AFTER_MS: f64 = 3_000.0;

/// A compile still going after `max(SUPERSEDE_AFTER_MS, TERMINATE_FACTOR ×
/// the slowest compile seen)`, for a module the user has since edited, is
/// terminated with its worker: Ctrl-C would wait for it (the worker sends
/// Ctrl-C only to the user's code), and a compile can loop (MicroHs's
/// instance resolution has no depth limit, see `real.cjs`). Terminating
/// costs a boot (about 1 s, 5 s on the slow laptop) and a cold compile, so
/// it is kept for compiles well past any normal one on this machine. A
/// terminated compile counts as seen ([`slowest_after_terminate`]), so on a
/// machine slower than the first limit each terminate doubles it, and a
/// cold compile can't be killed over and over while the user types.
pub const TERMINATE_FACTOR: f64 = 2.0;

/// The slowest compile seen, after terminating one that had run for
/// `elapsed` ms: it took at least that long.
pub fn slowest_after_terminate(slowest_compile: f64, elapsed: f64) -> f64 {
    slowest_compile.max(elapsed)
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
    /// The slowest compile seen this session, in ms (0 before any).
    pub slowest_compile: f64,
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
        let limit = SUPERSEDE_AFTER_MS.max(TERMINATE_FACTOR * f.slowest_compile);
        if f.source != newer_source && past(f.sent, limit) {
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
            slowest_compile: 0.0,
        }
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
        let f = InFlight { slowest_compile: 4_000.0, ..importing(A, 1_000.0) };
        assert_eq!(decide(&f, B, false, 6_000.0), Act::Leave);
        assert_eq!(decide(&f, B, false, 9_000.0), Act::Leave);
        assert_eq!(decide(&f, B, false, 9_001.0), Act::Terminate);
    }

    #[test]
    fn a_compile_slower_than_the_limit_finishes_however_the_user_types() {
        // A slow machine: every compile, the first and the cold one after a
        // terminate, takes 5 s. The user edits the module every 100 ms. Each
        // terminate must raise the limit, or no compile would ever finish.
        const COMPILE: f64 = 5_000.0;
        let mut slowest = 0.0;
        let mut terminates = 0;
        let mut sent = 0.0;
        loop {
            let f = InFlight { slowest_compile: slowest, ..importing(A, sent) };
            let killed = (1..)
                .map(|i| sent + 100.0 * f64::from(i))
                .take_while(|now| now - sent < COMPILE)
                .find(|now| decide(&f, B, false, *now) == Act::Terminate);
            let Some(now) = killed else { break };
            terminates += 1;
            assert!(terminates <= 2, "{terminates} terminates and still no compile");
            slowest = slowest_after_terminate(slowest, now - sent);
            sent = now + 1_000.0;
        }
        assert_eq!(terminates, 1);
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
