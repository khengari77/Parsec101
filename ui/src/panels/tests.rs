//! The test strings: a list and an editor for the selected one. Owned by
//! agent B; the bootstrap's version. The marks come from `derive.rs`
//! (agent D); this placeholder marks only the top-level spans.

use crate::bridge::codemirror::CodeEditor;
use crate::bridge::marks::Mark;
use crate::derive::cp_to_utf16;
use crate::state::use_app_state;
use leptos::prelude::*;

/// The examples and the selected one's editor.
#[component]
pub fn TestsPanel(
    /// Take the space the grammar leaves (the splitter fixed its height).
    #[prop(into, optional)]
    grow: Signal<bool>,
) -> impl IntoView {
    let state = use_app_state();
    let selected_index = Memo::new(move |_| {
        let id = state.selected_example.get();
        state.examples.with(|ex| ex.iter().position(|e| e.id == id))
    });
    // The editor's text; kept in step with the selected example both ways.
    let text = RwSignal::new(String::new());
    Effect::new(move |_| {
        if let Some(i) = selected_index.get() {
            let t = state.examples.with_untracked(|ex| ex[i].text.clone());
            text.set(t);
        }
    });
    Effect::new(move |_| {
        let t = text.get();
        if let Some(i) = selected_index.get_untracked()
            && state.examples.with_untracked(|ex| ex[i].text != t)
        {
            state.examples.update(|ex| ex[i].text = t);
        }
    });
    let marks = Signal::derive(move || {
        let Some(i) = selected_index.get() else { return Vec::new() };
        let input = text.get();
        state.last_trace.with(|doc| {
            let Some(ex) = doc.as_ref().and_then(|d| d.examples.get(i)) else { return Vec::new() };
            if ex.input != input {
                return Vec::new();
            }
            ex.spans
                .iter()
                .map(|s| {
                    Mark::new(cp_to_utf16(&input, s.start), cp_to_utf16(&input, s.end), "p101-span")
                        .attr("data-depth", "1")
                        .attr("title", s.name.clone())
                })
                .collect()
        })
    });
    let status_of = move |i: usize| {
        state.last_trace.with(|doc| {
            doc.as_ref().and_then(|d| d.examples.get(i)).map(|e| match e.status {
                trace_contract::Status::Ok => "ok",
                trace_contract::Status::Fail => "fail",
            })
        })
    };
    let tabs = move || state.examples.get().into_iter().enumerate().collect::<Vec<_>>();
    view! {
        <section
            class="p101-panel"
            data-panel="tests"
            aria-label="Test strings"
            style=move || if grow.get() { "flex: 1 1 0" } else { "flex: 0 0 auto" }
        >
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Test string"</h2>
                <div class="p101-panel-meta">
                    <span>{move || format!("{} code points", text.with(|t| t.chars().count()))}</span>
                </div>
            </header>
            <div class="p101-tabs" role="tablist" aria-label="Test strings">
                <For
                    each=tabs
                    key=|(i, e)| (*i, e.id)
                    children=move |(i, e)| {
                        let id = e.id;
                        view! {
                            <button
                                class="p101-tab"
                                role="tab"
                                aria-selected=move || (state.selected_example.get() == id).to_string()
                                on:click=move |_| state.selected_example.set(id)
                            >
                                <span class="p101-dot" data-status=move || status_of(i)></span>
                                {format!("#{}", i + 1)}
                            </button>
                        }
                    }
                />
            </div>
            <div class="p101-teststring p101-teststring--editor">
                <CodeEditor text=text marks=marks no_gutter=true label="Test string" />
            </div>
        </section>
    }
}

/// Every test string's expectation and verdict.
#[component]
pub fn UnitTestsPanel() -> impl IntoView {
    view! {
        <section class="p101-panel" data-panel="unit-tests" aria-label="Unit tests">
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Unit tests"</h2>
            </header>
        </section>
    }
}
