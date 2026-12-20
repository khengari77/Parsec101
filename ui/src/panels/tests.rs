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
pub fn TestsPanel() -> impl IntoView {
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
        if let Some(i) = selected_index.get_untracked() {
            if state.examples.with_untracked(|ex| ex[i].text != t) {
                state.examples.update(|ex| ex[i].text = t);
            }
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
                        .attr("data-depth", "0")
                        .attr("title", s.name.clone())
                })
                .collect()
        })
    });
    view! {
        <section class="p101-panel" data-panel="tests">
            <h2>"Test strings"</h2>
            <ul class="p101-examples">
                <For
                    each=move || state.examples.get()
                    key=|e| (e.id, e.text.clone())
                    children=move |e| {
                        let id = e.id;
                        view! {
                            <li>
                                <button
                                    class="p101-tab"
                                    class:is-selected=move || state.selected_example.get() == id
                                    on:click=move |_| state.selected_example.set(id)
                                >
                                    {e.text}
                                </button>
                            </li>
                        }
                    }
                />
            </ul>
            <CodeEditor text=text marks=marks no_gutter=true label="Test string" />
        </section>
    }
}
