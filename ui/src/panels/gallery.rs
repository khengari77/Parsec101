//! Examples, the left rail's gallery of grammars (content/gallery.rs).
//! Owned by agent E.
//!
//! A click loads the grammar's source, test strings and options into the
//! state, which runs it the way an edit does. In fixture mode (no worker)
//! it loads that grammar's golden trace instead.

use crate::content::gallery::{GRAMMARS, Grammar};
use crate::layout::RailSection;
use crate::state::{AppState, Options, use_app_state};
use crate::{fixture, permalink};
use leptos::prelude::*;

/// Loads a grammar into the state.
fn load(state: AppState, g: &'static Grammar, saved: Option<permalink::SavedDrafts>) {
    // The test editor re-reads its text only when the selected example's
    // index changes, and a new list selects index 0 again. Select nothing
    // first and fill the list on the next tick, so the editor sees a change.
    state.selected_example.set(u32::MAX);
    if fixture::query_param("fixture").is_some() {
        // Keep the address bar in step, so a reload shows the same grammar.
        if let Ok(url) = web_sys::Url::new(&window().location().href().unwrap_or_default()) {
            url.search_params().set("fixture", g.name);
            url.set_hash("");
            if let Ok(history) = window().history() {
                let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url.href()));
            }
        }
        state.selected_span.set(None);
        state.debug_step.set(None);
        leptos::task::spawn_local(fixture::load(state, g.name.to_owned()));
        return;
    }
    // A share link in the address bar no longer matches.
    permalink::clear_fragment();
    state.selected_span.set(None);
    state.hovered_span.set(None);
    state.debug_step.set(None);
    set_timeout(
        move || {
            state.source.set(g.source.to_owned());
            state.set_example_texts(g.examples());
            state.options.set(Options { cap: g.cap, tokens: g.tokens, ..Options::default() });
            // Not the visitor's work: it mustn't replace their draft.
            if let Some(saved) = saved {
                saved.filled(&state);
            }
        },
        std::time::Duration::ZERO,
    );
}

/// Examples.
#[component]
pub fn GalleryPanel() -> impl IntoView {
    let state = use_app_state();
    let saved = permalink::saved_drafts();
    let current = Memo::new(move |_| state.source.with(|s| GRAMMARS.iter().position(|g| g.source == s)));
    let items = GRAMMARS
        .iter()
        .enumerate()
        .map(|(i, g)| {
            view! {
                <li>
                    <button
                        class="p101-list-item"
                        title=g.blurb
                        aria-current=move || (current.get() == Some(i)).then_some("true")
                        on:click=move |_| load(state, g, saved)
                    >
                        <svg class="p101-icon" viewBox="0 0 16 16" aria-hidden="true">
                            <path d="M4 2.5h1.5L12 13.5M8 7.5L4 13.5" />
                        </svg>
                        <span class="p101-rail-label">{g.title}</span>
                        <span class="p101-list-item-meta p101-rail-label">{g.name}</span>
                    </button>
                </li>
            }
        })
        .collect_view();
    view! {
        <RailSection title="Examples" panel="gallery" meta=GRAMMARS.len().to_string()>
            <ul class="p101-list">{items}</ul>
            <p class="p101-hint p101-rail-label" style="margin: var(--p101-space-2) var(--p101-space-3) 0">
                {move || current.get().map_or("Your own grammar.", |i| GRAMMARS[i].blurb)}
            </p>
        </RailSection>
    }
}
