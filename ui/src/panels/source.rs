//! The parser's source editor. Owned by agent B; the bootstrap's version.

use crate::bridge::codemirror::{CodeEditor, Language};
use crate::bridge::marks::EditorDiagnostic;
use crate::state::{RunPhase, RunResult, use_app_state};
use leptos::prelude::*;

/// The Haskell module, with compile errors as diagnostics.
#[component]
pub fn SourcePanel() -> impl IntoView {
    let state = use_app_state();
    let diagnostics = Signal::derive(move || {
        state.run.with(|r| match &r.phase {
            RunPhase::Done(RunResult::Compile(ds) | RunResult::Rejected(ds)) => {
                ds.iter().map(|d| EditorDiagnostic::at_line(d.line, d.column, d.message.clone())).collect()
            }
            _ => Vec::new(),
        })
    });
    view! {
        <section class="p101-panel" data-panel="source" aria-label="Grammar" style="flex: 1 1 55%">
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Grammar"</h2>
                <div class="p101-panel-meta">
                    <span>"UserParser.hs"</span>
                </div>
            </header>
            <div class="p101-panel-body">
                <CodeEditor
                    text=state.source
                    language=Language::Haskell
                    diagnostics=diagnostics
                    label="Parser source (Haskell)"
                />
            </div>
        </section>
    }
}
