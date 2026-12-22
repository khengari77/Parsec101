//! The app's shared state (ui/CONTRACT.md, "State"): one [`AppState`] of
//! signals, provided through Leptos context. Panels read and write only
//! these signals and never call each other.
//!
//! Owned by the integrator; the bootstrap keeps it minimal.

use leptos::prelude::*;
use std::sync::Arc;
use trace_contract::TraceDoc;
use worker_client::protocol::{Diagnostic, RunId};

/// What an example is expected to do (Phase 4, unit tests).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Expect {
    /// No expectation.
    #[default]
    None,
    /// The parse succeeds.
    Parses,
    /// The parse fails.
    Fails,
    /// The parse succeeds and `show`s this value.
    Shows(String),
}

/// One test string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExampleInput {
    /// Stable id, for selection and keys.
    pub id: u32,
    /// The text given to the parser.
    pub text: String,
    /// What it should do.
    pub expect: Expect,
}

/// The run's options, passed to `RunOptions`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Options {
    /// Characters of `show` kept for a value (engine default 200).
    pub limit: Option<u64>,
    /// Trace events kept (engine default 2000).
    pub cap: Option<u64>,
    /// Log token parsers too.
    pub tokens: bool,
}

/// What `last_trace` was run on.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TraceRun {
    /// The tabs' ids, in the order of the trace's examples.
    pub ids: Vec<u32>,
    /// The run's value limit (`None`: the engine default).
    pub limit: Option<u64>,
    /// The run's event cap (`None`: the engine default).
    pub cap: Option<u64>,
}

/// How a run ended, for the panels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunResult {
    /// The parser ran on every example.
    Trace(Arc<TraceDoc>),
    /// The module didn't compile.
    Compile(Vec<Diagnostic>),
    /// The parser threw while running.
    Runtime(String),
    /// Parsec101 itself failed (the trace didn't decode): a bug of ours,
    /// not the user's.
    Internal(String),
    /// The source guard refused the module.
    Rejected(Vec<Diagnostic>),
    /// The run took too long.
    TimedOut,
    /// The worker died.
    Crashed(String),
    /// The runtime can't start.
    Broken(String),
    /// The user cancelled the run.
    Cancelled,
}

/// Where the current run stands.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum RunPhase {
    /// Nothing has run yet.
    #[default]
    Idle,
    /// The worker is booting.
    Booting {
        /// Percent, from 0 to 100, when known.
        progress: Option<u8>,
    },
    /// The module is compiling.
    Compiling,
    /// The parser is running on the examples.
    Running,
    /// The run ended.
    Done(RunResult),
}

/// The run: its phase, id and timings.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RunState {
    /// Where it stands.
    pub phase: RunPhase,
    /// The worker client's id for it.
    pub id: Option<RunId>,
    /// Milliseconds per part (`write`, `compile`, `run`, `total`), as the worker reports them.
    pub timings: serde_json::Map<String, serde_json::Value>,
}

pub use crate::derive::{NodeId, SpanId};

/// The page's mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Spans and match information.
    #[default]
    Match,
    /// Step through the attempts.
    Debugger,
    /// Each test string's expectation and verdict, as a table.
    UnitTests,
}

/// The colour theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Theme {
    /// Light.
    Light,
    /// Dark.
    Dark,
    /// Follow the system.
    #[default]
    System,
}

/// Every signal the panels share.
#[derive(Clone, Copy)]
pub struct AppState {
    /// The Haskell module.
    pub source: RwSignal<String>,
    /// The test strings, in order; the trace's examples line up with them.
    /// Their ids come from [`AppState::new_example_id`].
    pub examples: RwSignal<Vec<ExampleInput>>,
    /// Where new examples' ids come from: never one used before in this
    /// page session, since results are paired with tabs by id.
    pub example_ids: StoredValue<crate::shell::TabIds>,
    /// The id of the selected example.
    pub selected_example: RwSignal<u32>,
    /// The run's options.
    pub options: RwSignal<Options>,
    /// The current run. Written only by the runtime (runtime.rs).
    pub run: RwSignal<RunState>,
    /// The last good trace. Written only by the runtime (runtime.rs) and the fixture loader.
    pub last_trace: RwSignal<Option<Arc<TraceDoc>>>,
    /// What `last_trace` was run on: a tab's entry is found by its id, and a
    /// value is cut by the run's limit, not by the tabs and options now.
    /// Written with `last_trace`, just before it.
    pub trace_run: RwSignal<TraceRun>,
    /// `last_trace` is for an older state of the editors (an edit is
    /// waiting for its run, or its run is in flight): draw it dimmed.
    /// Written only by the runtime.
    pub stale: RwSignal<bool>,
    /// The error on screen (never `Trace`): set when a run fails, kept while
    /// the next run is in flight, cleared when a run produces a trace. Unlike
    /// `run.phase` it doesn't blink out during the next compile, so editor
    /// markers can read it. Errors from a state the user already left are
    /// never set. Written only by the runtime.
    pub problem: RwSignal<Option<RunResult>>,
    /// Run the current state now, with no pause, even if it already ran
    /// (Ctrl+Enter): `state.run_now.notify()`.
    pub run_now: Trigger,
    /// The selected span.
    pub selected_span: RwSignal<Option<SpanId>>,
    /// The span under the pointer.
    pub hovered_span: RwSignal<Option<SpanId>>,
    /// A hovered code-point range, and the attempt-tree node it came from.
    /// Any view can set it, and every view shows it.
    pub hovered_range: RwSignal<Option<(usize, usize, Option<NodeId>)>>,
    /// An index into the selected example's `attempts`.
    pub debug_step: RwSignal<Option<usize>>,
    /// Match or debugger.
    pub mode: RwSignal<Mode>,
    /// The colour theme.
    pub theme: RwSignal<Theme>,
}

impl AppState {
    /// Empty state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            source: RwSignal::new(String::new()),
            examples: RwSignal::new(Vec::new()),
            example_ids: StoredValue::new(crate::shell::TabIds::default()),
            selected_example: RwSignal::new(0),
            options: RwSignal::new(Options::default()),
            run: RwSignal::new(RunState::default()),
            last_trace: RwSignal::new(None),
            trace_run: RwSignal::new(TraceRun::default()),
            stale: RwSignal::new(false),
            problem: RwSignal::new(None),
            run_now: Trigger::new(),
            selected_span: RwSignal::new(None),
            hovered_span: RwSignal::new(None),
            hovered_range: RwSignal::new(None),
            debug_step: RwSignal::new(None),
            mode: RwSignal::new(Mode::default()),
            theme: RwSignal::new(Theme::default()),
        }
    }

    /// A new example id, never used before in this page session.
    pub fn new_example_id(&self) -> u32 {
        let tabs: Vec<u32> = self.examples.with_untracked(|ex| ex.iter().map(|e| e.id).collect());
        self.example_ids.try_update_value(|ids| ids.take(&tabs)).expect("the state lives as long as the page")
    }

    /// Replaces the examples, giving them new ids, and selects the first.
    pub fn set_examples(&self, examples: impl IntoIterator<Item = (String, Expect)>) {
        let list: Vec<ExampleInput> = examples
            .into_iter()
            .map(|(text, expect)| ExampleInput { id: self.new_example_id(), text, expect })
            .collect();
        let first = list.first().map_or(0, |e| e.id);
        self.examples.set(list);
        self.selected_example.set(first);
    }

    /// Replaces the examples with these texts (new ids, no expectations)
    /// and selects the first.
    pub fn set_example_texts(&self, texts: Vec<String>) {
        self.set_examples(texts.iter().map(|t| (crate::permalink::newlines(t), Expect::None)));
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// The state from context. Panics outside `App`.
#[must_use]
pub fn use_app_state() -> AppState {
    use_context::<AppState>().expect("AppState is provided by App")
}
