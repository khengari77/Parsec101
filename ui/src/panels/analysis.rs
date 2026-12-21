//! What the analysis panels share (agent D): the selected example with its
//! attempt tree, sentence parts as views, and the highlight half of the
//! test-string editor ([`test_string_marks`], which agent B calls).

use crate::bridge::marks::Mark;
use crate::derive::{self, AttemptTree, ExplainCtx, Overlay, Part, Sentence};
use crate::state::{AppState, Mode, use_app_state};
use crate::{shell, verdict};
use leptos::prelude::*;
use std::sync::Arc;
use trace_contract::Example;

/// The selected example of the last trace, with what every panel derives.
#[derive(Debug, PartialEq)]
pub struct Current {
    /// The tab's index in `examples` (its entry in the trace can be at
    /// another: the trace is paired by tab id).
    pub index: usize,
    /// The example.
    pub example: Example,
    /// Its attempt tree.
    pub tree: AttemptTree,
    /// The input's code points.
    pub cps: Vec<char>,
    /// Where the error became final, for a failure.
    pub error_step: Option<usize>,
}

/// The index of the selected example; 0 when the id is not in the list.
pub fn selected_index(state: AppState) -> Memo<usize> {
    Memo::new(move |_| {
        let id = state.selected_example.get();
        state.examples.with(|ex| ex.iter().position(|e| e.id == id)).unwrap_or(0)
    })
}

/// The selected example's entry in `last_trace`, or `None` when the trace
/// has none for it (`shell::entry_for`: found by the tab's id, and for
/// other text only while a run is pending, when the panels show it dimmed
/// as the last run's).
pub fn current(state: AppState) -> Memo<Option<Arc<Current>>> {
    let index = selected_index(state);
    Memo::new(move |_| {
        let i = index.get();
        let (id, text) = state.examples.with(|ex| ex.get(i).map(|e| (e.id, e.text.clone())))?;
        let stale = state.stale.get();
        state.trace_run.with(|run| {
            state.last_trace.with(|doc| {
                let example = shell::entry_for(&doc.as_ref()?.examples, &run.ids, id, &text, stale)?.clone();
                let index = i;
                let tree = derive::attempt_tree(&example.attempts);
                let error_step = derive::error_step(&example);
                let cps = example.input.chars().collect();
                Some(Arc::new(Current { index, example, tree, cps, error_step }))
            })
        })
    })
}

/// The explanation of the selected example (docs/interface.md, 5), with
/// the choice runs of every example of the trace (rule F7).
pub fn sentences(state: AppState, cur: Memo<Option<Arc<Current>>>) -> Memo<Vec<Sentence>> {
    Memo::new(move |_| {
        let Some(c) = cur.get() else { return Vec::new() };
        let limit = Some(state.trace_run.with(|r| r.limit).unwrap_or(verdict::DEFAULT_LIMIT));
        state.last_trace.with_untracked(|doc| {
            let trees: Vec<AttemptTree> = doc
                .iter()
                .flat_map(|d| d.examples.iter())
                .map(|e| derive::attempt_tree(&e.attempts))
                .collect();
            let runs = derive::choice_runs(&trees);
            derive::explain(&c.example, &c.tree, ExplainCtx { runs: Some(&runs), limit })
        })
    })
}

/// Opens node `id`'s close (`close`) or enter in the debugger, as a click
/// on a chain link, an alternative or a sentence does.
pub fn open_node(state: AppState, c: &Current, id: usize, close: bool) {
    let n = c.tree.node(id);
    let step = if close { n.close.or(n.enter) } else { n.enter.or(n.close) };
    open_step(state, c, step);
}

/// How many examples of the last trace failed or threw, and how many there
/// are.
pub fn fail_count(state: AppState) -> Memo<Option<(usize, usize)>> {
    Memo::new(move |_| {
        state.last_trace.with(|doc| {
            doc.as_ref().map(|d| {
                let failed = d.examples.iter().filter(|e| e.status != trace_contract::Status::Ok).count();
                (failed, d.examples.len())
            })
        })
    })
}

thread_local! {
    /// The example `debug_step` was last set for: (index, input, events).
    static STEP_FOR: std::cell::RefCell<Option<(usize, String, usize)>> =
        const { std::cell::RefCell::new(None) };
}

fn step_key(c: &Current) -> (usize, String, usize) {
    (c.index, c.example.input.clone(), c.example.attempts.len())
}

/// Whether `debug_step` was set for this example; marks it so from now on.
/// The debugger opens a new example at its first step (a success) or its
/// error step (a failure), and keeps the step of one it has seen.
pub fn claim_step(c: &Current) -> bool {
    let key = step_key(c);
    STEP_FOR.with(|s| s.replace(Some(key.clone())) == Some(key))
}

/// Opens step `step` of the example `c` in the debugger.
pub fn open_step(state: AppState, c: &Current, step: Option<usize>) {
    if let Some(step) = step {
        claim_step(c);
        state.debug_step.set(Some(step));
    }
    state.mode.set(Mode::Debugger);
}

/// Sets the hovered range (code points), or clears it.
pub fn hover(state: AppState, range: Option<(u64, u64)>, node: Option<usize>) {
    let to_usize = |x: u64| usize::try_from(x).unwrap_or(usize::MAX);
    state.hovered_range.set(range.map(|(a, b)| (to_usize(a), to_usize(b), node)));
}

/// Sentence parts as inline views: labels bold in `<bdi>`, quoted input
/// and code in monospace.
pub fn parts_view(parts: &[Part]) -> Vec<AnyView> {
    parts
        .iter()
        .map(|p| match p {
            Part::Str(s) => s.clone().into_any(),
            Part::Label(l) => view! { <strong><bdi>{l.clone()}</bdi></strong> }.into_any(),
            Part::Text { quoted, .. } => {
                view! { <code class="p101-mono" dir="auto">{quoted.clone()}</code> }.into_any()
            }
            Part::Code(c) => view! { <code class="p101-mono p101-tok-kw">{c.clone()}</code> }.into_any(),
        })
        .collect()
}

/// An outcome tag: glyph and word in a badge, so colour is never the only
/// signal (docs/interface.md, 2.3).
pub fn tag_view(status: Option<&'static str>, glyph: &'static str, word: &'static str) -> impl IntoView {
    view! {
        <span class="p101-badge" data-status=status>
            <span aria-hidden="true">{glyph}</span>
            {word}
        </span>
    }
}

/// The test string's marks, in the editor's two layers (`CodeEditor`'s
/// `spans` and `marks`): the span marks, made once per trace; then the
/// selected and hovered spans, the error caret or the debugger's cursor,
/// progress and subject, and the hovered range, which change on every
/// hover and step. UTF-16. Both empty while `text` differs from the traced
/// input (the trace is stale).
///
/// The test-string editor (`panels::tests`) shows these.
pub fn test_string_marks(
    state: AppState,
    text: Signal<String>,
) -> (Signal<Arc<Vec<Mark>>>, Signal<Vec<Mark>>) {
    let cur = current(state);
    // A new trace or example makes new layers; nothing else does.
    let layers = Memo::new_with_compare(
        move |_| cur.get().map(|c| Arc::new(derive::SpanMarks::new(&c.example.input, &c.example.spans))),
        |old, new| !matches!((old, new), (Some(None), Some(None))),
    );
    let fresh =
        Memo::new(move |_| cur.with(|c| c.as_ref().is_some_and(|c| text.with(|t| *t == c.example.input))));
    let spans = Signal::derive(move || {
        let base = layers.with(|l| l.as_ref().map(|l| l.base().clone()));
        base.filter(|_| fresh.get()).unwrap_or_default()
    });
    let marks = Signal::derive(move || {
        if !fresh.get() {
            return Vec::new();
        }
        let Some(c) = cur.get() else { return Vec::new() };
        let selected = state.selected_span.get();
        let hovered = state.hovered_span.get();
        let mut marks = layers.with(|l| l.as_ref().map(|l| l.picked(selected, hovered))).unwrap_or_default();
        let debugging = state.mode.get() == Mode::Debugger;
        let overlay = Overlay {
            debug_step: if debugging { state.debug_step.get() } else { None },
            hovered_range: state.hovered_range.get().map(|(a, b, _)| (a as u64, b as u64)),
            error: !debugging,
        };
        marks.extend(derive::overlay_marks(&c.example, Some(&c.tree), &overlay));
        marks
    });
    (spans, marks)
}

/// Wraps a panel's body: dimmed, with `data-stale="true"`, while the trace
/// on screen belongs to an older state of the editors (`AppState::stale`).
#[component]
pub fn StaleDim(children: Children) -> impl IntoView {
    let state = use_app_state();
    let stale = move || state.stale.get();
    view! {
        <div
            data-stale=move || stale().then_some("true")
            aria-busy=move || stale().then_some("true")
            style=move || {
                if stale() { "opacity: 0.55; transition: opacity 120ms" } else { "transition: opacity 120ms" }
            }
        >
            {children()}
        </div>
    }
}
