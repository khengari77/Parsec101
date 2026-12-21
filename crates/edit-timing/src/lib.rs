//! When does an edit start a run?
//!
//! A pure state machine with no clock, timers or I/O. The caller (the Leptos
//! UI) passes the current time in milliseconds to every call, starts the runs
//! that [`Scheduler::poll`] hands back, sets one timer for
//! [`Scheduler::next_wakeup`], and reports what the worker says. That keeps
//! every rule here testable with simulated time; see `tests/properties.rs`.
//!
//! The rules, with the default [`Timing`]:
//!
//! - **Test-string edits** run after a 200 ms pause in typing, because the
//!   worker skips compiling when only the examples changed (0.34 to 0.65 s
//!   in Phase 0).
//! - **Code edits** run after a 300 ms pause when the module parses cleanly,
//!   and after a 1.5 s pause when it doesn't, so a half-typed line doesn't
//!   produce an error while the user is still thinking. After the long pause
//!   the run goes ahead anyway, so the user sees MicroHs's own error and a
//!   wrong parse check can't block a run.
//! - **One run at a time.** The worker is serial. Edits made while a run is
//!   in flight wait for it, then the newest state runs once. Ending the run
//!   in flight early for a newer state is the caller's choice (the UI
//!   cancels a long harness, and terminates a compile that loops); the
//!   scheduler hears it as [`Outcome::Cancelled`].
//! - **The last state run isn't run again by itself.** Undoing back to the
//!   last state run cancels the pending run; only the Run button reruns it.
//!   An older state the user returns to (A, then B, then back to A) does run
//!   again.
//! - **A rejected module isn't recompiled for a test-string edit.** When the
//!   last run ended in a compile error and the module is unchanged, editing
//!   the test strings starts no run: the result would be the same error, and
//!   that error stays on screen.
//! - **Run applies to the state it was pressed on.** Pressing Run and then
//!   editing again cancels the press, so half-typed code still waits for the
//!   pause.
//! - **Stale, not blank.** The last good result stays on screen, marked stale,
//!   until a newer one replaces it. A successful result from a superseded
//!   state is still shown (it is newer than what was on screen), but an error
//!   from a superseded state is held back, so errors never flash up for code
//!   the user has already changed. It appears only if the user undoes back
//!   to that state, which won't run again by itself. A compile error depends
//!   only on the module, so for one "the same state" means the same module,
//!   whatever the test strings.

/// How many past type-check verdicts are remembered for undo.
pub const VERDICTS_KEPT: usize = 32;

/// Milliseconds on the caller's clock (`performance.now()` rounded down).
pub type Millis = u64;

/// Identifies a run. Increases by one for every run started.
pub type RunId = u64;

/// The pauses, in milliseconds. They can be changed at any time with
/// [`Scheduler::set_timing`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// Pause when only the test strings differ from what the worker holds
    /// compiled.
    pub examples: Millis,
    /// Pause after a code edit when the parse check found no errors.
    pub code_clean: Millis,
    /// Pause after a code edit when the parse check found errors.
    pub code_errors: Millis,
    /// Pause after a code edit while the parse check hasn't answered (for
    /// example while tree-sitter is still loading).
    pub code_unknown: Millis,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { examples: 200, code_clean: 300, code_errors: 1500, code_unknown: 700 }
    }
}

/// What the parse check said about the current module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxHint {
    Clean,
    Errors,
    Unknown,
}

/// The state in the editors, as keys the caller computes (for example a
/// hash of the text). Equal keys must mean equal text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Snapshot {
    pub source: u64,
    pub examples: u64,
}

/// A change made in an editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Source { key: u64, syntax: SyntaxHint },
    Examples { key: u64 },
}

/// What a started run is expected to do. The worker decides for itself
/// whether to recompile; this is the scheduler's prediction, used for the
/// pause and for the UI's progress text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// The module differs from what the worker holds compiled.
    Compile,
    /// Only the test strings changed.
    ExamplesOnly,
}

/// A run the caller should start now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartRun {
    pub id: RunId,
    pub snapshot: Snapshot,
    pub kind: RunKind,
}

/// How a run ended, as the worker client reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The harness ran and returned results (an example that fails to parse
    /// is a result, not an error).
    Ran,
    /// The module didn't compile or type-check.
    CompileError,
    /// The module compiled but the program threw.
    RuntimeError,
    /// The run was cancelled: by the user, or for a newer state. The worker
    /// keeps the module it compiled (it gets Ctrl-C only in the user's
    /// code, and says the module compiled before the cancelled answer), so
    /// a test-string edit after it is an examples-only run. If the worker was
    /// replaced after all (the cancel's grace ran out, or it was
    /// terminated), the new worker compiles anyway: only the pause was the
    /// shorter one, and the worker's compiled message still says when the
    /// harness starts.
    Cancelled,
    /// The worker client's timeout fired and the worker was replaced.
    Timeout,
    /// The runtime crashed (out of memory, abort) and the worker was replaced.
    Crash,
}

impl Outcome {
    /// Whether the module compiled, if this outcome says.
    pub fn compiled(self) -> Option<bool> {
        match self {
            Outcome::Ran | Outcome::RuntimeError => Some(true),
            Outcome::CompileError => Some(false),
            Outcome::Cancelled | Outcome::Timeout | Outcome::Crash => None,
        }
    }

    /// The worker client threw the worker away after this outcome.
    pub fn replaced_worker(self) -> bool {
        matches!(self, Outcome::Timeout | Outcome::Crash)
    }
}

/// MicroHs's verdict on the current module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeCheck {
    /// Not checked yet.
    Unknown,
    /// A run that compiles this module is in flight.
    Checking,
    /// MicroHs compiled it: it parses and type-checks.
    Ok,
    /// MicroHs rejected it.
    Failed,
}

/// A finished run, as shown on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub id: RunId,
    pub snapshot: Snapshot,
    pub outcome: Outcome,
    /// The editors no longer hold the state this run used (for a compile
    /// error, its module): draw it dimmed.
    pub stale: bool,
}

/// Everything the UI needs to draw the result area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// The newest run that produced results. Its match views stay on screen
    /// until a newer run produces results.
    pub results: Option<Shown>,
    /// The newest error (compile error, runtime error, timeout or crash)
    /// since the last run that produced results. An error for a state the
    /// user had already left when it arrived is only shown if the editors
    /// return to that state.
    pub problem: Option<Shown>,
    /// A run is in flight.
    pub running: bool,
    /// A run of the current state will start after the pause, or once the
    /// worker is free.
    pub pending: bool,
    /// MicroHs's verdict on the current module.
    pub type_check: TypeCheck,
    /// The parse check's verdict on the current module.
    pub syntax: SyntaxHint,
}

#[derive(Clone, Copy, Debug)]
struct Finished {
    id: RunId,
    snapshot: Snapshot,
    outcome: Outcome,
    /// The editors still held this run's state when it finished.
    arrived_current: bool,
}

/// The scheduler. See the crate documentation for the rules.
#[derive(Clone, Debug)]
pub struct Scheduler {
    timing: Timing,
    current: Snapshot,
    syntax: SyntaxHint,
    /// Time of the last edit, or `None` before the first one.
    last_edit_at: Option<Millis>,
    /// The Run button was pressed on this state and its run hasn't started
    /// yet. An edit to another state cancels it.
    forced: Option<Snapshot>,
    in_flight: Option<StartRun>,
    next_id: RunId,
    /// Snapshot of the last run started, in flight or finished.
    last_started: Option<Snapshot>,
    /// Module the worker holds compiled, as far as we know.
    worker_has: Option<u64>,
    /// Module a run in flight is compiling, until MicroHs answers.
    checking: Option<u64>,
    /// MicroHs's verdicts on recent modules, newest first: (module key,
    /// compiled). Kept so an undo shows the old verdict again.
    verdicts: Vec<(u64, bool)>,
    results: Option<Finished>,
    problem: Option<Finished>,
}

impl Scheduler {
    /// A scheduler for the editors' initial state. The first
    /// [`Scheduler::poll`] starts a run straight away, so the page shows
    /// results on load.
    pub fn new(timing: Timing, initial: Snapshot, syntax: SyntaxHint) -> Self {
        Scheduler {
            timing,
            current: initial,
            syntax,
            last_edit_at: None,
            forced: None,
            in_flight: None,
            next_id: 1,
            last_started: None,
            worker_has: None,
            checking: None,
            verdicts: Vec::new(),
            results: None,
            problem: None,
        }
    }

    pub fn timing(&self) -> Timing {
        self.timing
    }

    pub fn set_timing(&mut self, timing: Timing) {
        self.timing = timing;
    }

    /// The state in the editors.
    pub fn current(&self) -> Snapshot {
        self.current
    }

    /// The run in flight, if any.
    pub fn in_flight(&self) -> Option<StartRun> {
        self.in_flight
    }

    /// The user changed an editor. Restarts the pause.
    pub fn edit(&mut self, now: Millis, edit: Edit) {
        match edit {
            Edit::Source { key, syntax } => {
                self.current.source = key;
                self.syntax = syntax;
            }
            Edit::Examples { key } => self.current.examples = key,
        }
        if self.forced != Some(self.current) {
            self.forced = None;
        }
        self.last_edit_at = Some(now);
    }

    /// The parse check answered after the edit (for example once
    /// tree-sitter has loaded). Ignored unless `source` is still the current
    /// module. Doesn't restart the pause.
    pub fn set_syntax(&mut self, source: u64, syntax: SyntaxHint) {
        if source == self.current.source {
            self.syntax = syntax;
        }
    }

    /// The user pressed Run: run the current state as soon as the worker is
    /// free, with no pause, even if this state already ran. A later edit to
    /// another state cancels the press.
    pub fn run_now(&mut self) {
        self.forced = Some(self.current);
    }

    fn pressed(&self) -> bool {
        self.forced == Some(self.current)
    }

    /// The current module differs from what the worker holds compiled, so
    /// the next run compiles.
    pub fn needs_compile(&self) -> bool {
        self.worker_has != Some(self.current.source)
    }

    /// The pause that applies to the current state.
    pub fn pause(&self) -> Millis {
        if !self.needs_compile() {
            return self.timing.examples;
        }
        match self.syntax {
            SyntaxHint::Clean => self.timing.code_clean,
            SyntaxHint::Errors => self.timing.code_errors,
            SyntaxHint::Unknown => self.timing.code_unknown,
        }
    }

    /// The editors differ from the last run started, and a run would tell
    /// the user something new.
    fn dirty(&self) -> bool {
        self.last_started != Some(self.current) && !self.holds_compile_error()
    }

    /// The last run started has finished with a compile error for the
    /// current module, so a run with other test strings would only repeat
    /// that error.
    fn holds_compile_error(&self) -> bool {
        self.in_flight.is_none()
            && self.problem.is_some_and(|p| {
                p.outcome == Outcome::CompileError
                    && p.id + 1 == self.next_id
                    && p.snapshot.source == self.current.source
            })
    }

    /// When a run of the current state is due, or `None` if none is wanted.
    /// Ignores whether the worker is busy.
    pub fn due_at(&self) -> Option<Millis> {
        if self.pressed() {
            return Some(0);
        }
        if !self.dirty() {
            return None;
        }
        Some(match self.last_edit_at {
            None => 0,
            Some(t) => t.saturating_add(self.pause()),
        })
    }

    /// When to call [`Scheduler::poll`] again if nothing else happens first.
    /// A time at or before now means at once. `None` means no timer: either
    /// nothing is wanted, or a run is in flight and the next decision comes
    /// with [`Scheduler::finished`].
    pub fn next_wakeup(&self) -> Option<Millis> {
        if self.in_flight.is_some() { None } else { self.due_at() }
    }

    /// Start a run if one is due and the worker is free. Call after every
    /// event and when the timer from [`Scheduler::next_wakeup`] fires.
    pub fn poll(&mut self, now: Millis) -> Option<StartRun> {
        if self.in_flight.is_some() || self.due_at()? > now {
            return None;
        }
        let kind = if self.needs_compile() { RunKind::Compile } else { RunKind::ExamplesOnly };
        let run = StartRun { id: self.next_id, snapshot: self.current, kind };
        self.next_id += 1;
        self.forced = None;
        self.last_started = Some(self.current);
        if kind == RunKind::Compile {
            // The worker forgets its compiled module when it starts compiling.
            self.worker_has = None;
            self.checking = Some(self.current.source);
        }
        self.in_flight = Some(run);
        Some(run)
    }

    /// The worker finished compiling for run `id`, before running the
    /// harness, so the type-check verdict can show early. Optional: without
    /// it, [`Scheduler::finished`] gives the same verdict later.
    pub fn compiled(&mut self, id: RunId, ok: bool) {
        let Some(run) = self.in_flight.filter(|r| r.id == id) else { return };
        self.record_compile(run.snapshot.source, ok);
    }

    fn record_compile(&mut self, source: u64, ok: bool) {
        self.checking = None;
        self.verdicts.retain(|(k, _)| *k != source);
        self.verdicts.insert(0, (source, ok));
        self.verdicts.truncate(VERDICTS_KEPT);
        self.worker_has = ok.then_some(source);
    }

    /// The worker client reported how run `id` ended. Ignored for any run
    /// other than the one in flight.
    pub fn finished(&mut self, id: RunId, outcome: Outcome) {
        let Some(run) = self.in_flight.filter(|r| r.id == id) else { return };
        self.in_flight = None;
        match outcome.compiled() {
            // A compile run without an early `compiled` call, or an
            // examples-only run that unexpectedly failed to compile.
            Some(ok) if self.checking.is_some() || !ok => self.record_compile(run.snapshot.source, ok),
            _ => {}
        }
        self.checking = None;
        if outcome.replaced_worker() {
            // The replacement worker has compiled nothing yet.
            self.worker_has = None;
        }
        let done = Finished { id, snapshot: run.snapshot, outcome, arrived_current: false };
        let done = Finished { arrived_current: self.is_current(&done), ..done };
        if outcome == Outcome::Ran {
            self.results = Some(done);
            self.problem = None;
        } else {
            self.problem = Some(done);
        }
    }

    /// The editors hold the state `f` reports on: the same module for a
    /// compile error, otherwise the same module and test strings.
    fn is_current(&self, f: &Finished) -> bool {
        if f.outcome == Outcome::CompileError {
            f.snapshot.source == self.current.source
        } else {
            f.snapshot == self.current
        }
    }

    /// What to draw.
    pub fn view(&self) -> View {
        let shown = |f: Finished| Shown {
            id: f.id,
            snapshot: f.snapshot,
            outcome: f.outcome,
            stale: !self.is_current(&f),
        };
        let verdict = self.verdicts.iter().find(|(k, _)| *k == self.current.source);
        let type_check = match (self.checking, verdict) {
            (Some(k), _) if k == self.current.source => TypeCheck::Checking,
            (_, Some((_, true))) => TypeCheck::Ok,
            (_, Some((_, false))) => TypeCheck::Failed,
            (_, None) => TypeCheck::Unknown,
        };
        View {
            results: self.results.map(shown),
            // An error that arrived after its code had changed stays hidden,
            // unless the editors go back to that state (an undo), because
            // that state won't run again by itself.
            problem: self.problem.filter(|p| p.arrived_current || self.is_current(p)).map(shown),
            running: self.in_flight.is_some(),
            pending: self.pressed() || self.dirty(),
            type_check,
            syntax: self.syntax,
        }
    }
}
