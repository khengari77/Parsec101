//! The parser's source editor. Owned by agent B.
//!
//! Compile errors, refusals and runtime errors become editor diagnostics
//! (a gutter dot and a wavy underline, with a hover card) and a message
//! list under the editor; a click on a message's place puts the cursor
//! there. They come from `state.problem`, which the runtime keeps while
//! the next run compiles and clears when a run succeeds.

use crate::bridge::codemirror::{CodeEditor, Language};
use crate::bridge::marks::EditorDiagnostic;
use crate::permalink::{MAX_SOURCE_BYTES, accepts, refused};
use crate::shell::{location_in, parser_type};
use crate::state::{RunPhase, RunResult, RunState, use_app_state};
use leptos::prelude::*;

/// One problem in the source, for the list and the editor.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Problem {
    line: Option<u32>,
    column: Option<u32>,
    message: String,
}

impl Problem {
    fn place(&self) -> Option<String> {
        match (self.line, self.column) {
            (Some(l), Some(c)) => Some(format!("line {l}, column {c}")),
            (Some(l), None) => Some(format!("line {l}")),
            _ => None,
        }
    }
}

/// The problems in an error the runtime keeps on screen.
fn problems_of(problem: Option<&RunResult>) -> Vec<Problem> {
    match problem {
        Some(RunResult::Compile(ds) | RunResult::Rejected(ds)) => ds
            .iter()
            .map(|d| Problem { line: d.line, column: d.column, message: d.message.clone() })
            .collect(),
        Some(RunResult::Runtime(message)) => {
            let (line, column) = location_in(message).unzip();
            vec![Problem { line, column: column.flatten(), message: message.clone() }]
        }
        _ => Vec::new(),
    }
}

/// The badge in the header: (status, text).
fn badge(run: &RunState) -> Option<(&'static str, String)> {
    let ms = |k: &str| run.timings.get(k).and_then(serde_json::Value::as_f64);
    Some(match &run.phase {
        RunPhase::Idle => return None,
        RunPhase::Booting { progress: Some(p) } => ("running", format!("starting · {p}%")),
        RunPhase::Booting { progress: None } => ("running", "starting".to_string()),
        RunPhase::Compiling => ("running", "compiling".to_string()),
        RunPhase::Running => ("running", "running".to_string()),
        RunPhase::Done(r) => match r {
            RunResult::Trace(_) => match ms("compile").or_else(|| ms("total")) {
                Some(t) => ("ok", format!("compiled · {:.1} s", t / 1000.0)),
                None => ("ok", "compiled".to_string()),
            },
            RunResult::Compile(ds) => ("fail", plural(ds.len(), "compile error")),
            RunResult::Rejected(_) => ("fail", "refused".to_string()),
            RunResult::Runtime(_) => ("fail", "runtime error".to_string()),
            RunResult::Internal(_) => ("fail", "internal error".to_string()),
            RunResult::TimedOut => ("warn", "timed out".to_string()),
            RunResult::Crashed(_) => ("fail", "crashed".to_string()),
            RunResult::Broken(_) => ("fail", "unavailable".to_string()),
            RunResult::Cancelled => ("warn", "cancelled".to_string()),
        },
    })
}

fn plural(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// The Haskell module, with its errors.
#[component]
pub fn SourcePanel(
    /// The panel's `<section>`, for the splitter.
    #[prop(optional)]
    node_ref: NodeRef<leptos::html::Section>,
    /// A fixed height set by the splitter; `None` shares the space.
    #[prop(into, optional)]
    height: Signal<Option<f64>>,
) -> impl IntoView {
    let state = use_app_state();
    // The runtime keeps the error while the fix compiles and clears it on
    // the next trace.
    let problems = Memo::new(move |_| state.problem.with(|p| problems_of(p.as_ref())));
    let diagnostics = Signal::derive(move || {
        problems.with(|ps| {
            ps.iter()
                .filter(|p| p.line.is_some())
                .map(|p| EditorDiagnostic::at_line(p.line, p.column, p.message.clone()))
                .collect::<Vec<_>>()
        })
    });
    let goto = RwSignal::new(None::<(u32, u32, u32)>);
    let jump =
        move |line: u32, column: u32| goto.update(|g| *g = Some((line, column, g.map_or(0, |g| g.2 + 1))));
    // An edit past what a link holds is undone with a word, never cut: the
    // editor takes back the text from before it.
    let refusal = RwSignal::new(None::<String>);
    Effect::new(move |prev: Option<String>| {
        let now = state.source.get();
        match prev {
            Some(old) if old == now => old,
            Some(old) if !accepts(&old, &now, MAX_SOURCE_BYTES) => {
                refusal.set(Some(refused("The grammar", MAX_SOURCE_BYTES)));
                state.source.set(old.clone());
                old
            }
            _ => {
                refusal.set(None);
                now
            }
        }
    });
    let sig = Memo::new(move |_| state.source.with(|s| parser_type(s)));
    let badge = Memo::new(move |_| state.run.with(badge));
    // One of the visitor's grammars shows its own name; the module is still
    // `UserParser`, which the harness imports.
    let mine = crate::mine::my_grammars();
    let file = Memo::new(move |_| mine.and_then(crate::mine::MyGrammars::selected));
    view! {
        <section
            class="p101-panel"
            data-panel="source"
            aria-label="Grammar"
            node_ref=node_ref
            style=move || match height.get() {
                // In a smaller window than the one it was dragged in, the
                // test string keeps the room the splitter leaves it.
                Some(h) => format!("flex: 0 0 {h:.0}px; max-height: max(120px, calc(100% - 300px))"),
                None => "flex: 1 1 55%".to_string(),
            }
        >
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Grammar"</h2>
                {move || {
                    sig.get()
                        .map(|t| {
                            view! {
                                <span class="p101-sig" title="The entry point's type">
                                    <span class="p101-sig-name">"parser"</span>
                                    " "
                                    <span class="p101-sig-op">"::"</span>
                                    " "
                                    <span class="p101-sig-type">{t}</span>
                                </span>
                            }
                        })
                }}
                <div class="p101-panel-meta">
                    <span
                        data-testid="source-file"
                        title=move || {
                            file.get()
                                .map(|n| format!("Your grammar {n}; the module is still UserParser, as the runner expects"))
                        }
                    >
                        {move || file.get().map_or_else(|| "UserParser.hs".to_owned(), |n| crate::mine::file_name(&n))}
                    </span>
                    {move || {
                        badge.get().map(|(status, text)| view! { <span class="p101-badge" data-status=status>{text}</span> })
                    }}
                </div>
            </header>
            <div class="p101-panel-body p101-source-body">
                <CodeEditor
                    text=state.source
                    language=Language::Haskell
                    diagnostics=diagnostics
                    goto=goto
                    label="Parser source (Haskell)"
                />
            </div>
            {move || {
                refusal.get().map(|why| view! { <p class="p101-hint p101-refusal" role="status">{why}</p> })
            }}
            <Show when=move || problems.with(|p| !p.is_empty())>
                <div class="p101-diag-list" role="list" aria-label="Problems in the source">
                    <For
                        each=move || problems.get().into_iter().enumerate()
                        key=|(i, p)| (*i, p.clone())
                        children=move |(_, p)| {
                            let place = p.place();
                            let at = p.line.map(|l| (l, p.column.unwrap_or(1)));
                            view! {
                                <div class="p101-diag-message" data-status="fail" role="listitem">
                                    {match (place, at) {
                                        (Some(place), Some((l, c))) => {
                                            view! {
                                                <button
                                                    class="p101-diag-place"
                                                    title="Put the cursor there"
                                                    on:click=move |_| jump(l, c)
                                                >
                                                    {place}
                                                </button>
                                            }
                                                .into_any()
                                        }
                                        _ => ().into_any(),
                                    }}
                                    <span class="p101-diag-text">{p.message.clone()}</span>
                                </div>
                            }
                        }
                    />
                </div>
            </Show>
        </section>
    }
}
