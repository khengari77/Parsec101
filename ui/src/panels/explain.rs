//! The explanation, a rail section (agent D): the sentences of
//! `derive::explain` for the selected example (docs/interface.md, section 5).
//! Hovering or focusing a sentence highlights its range in the test string;
//! a click selects its span or opens its step in the debugger.

use super::analysis::{Current, StaleDim, current, hover, open_node, parts_view, sentences};
use crate::derive::Sentence;
use crate::layout::RailSection;
use crate::state::{AppState, RunPhase, RunResult, use_app_state};
use leptos::prelude::*;
use std::sync::Arc;

/// The explanation.
#[component]
pub fn ExplainPanel() -> impl IntoView {
    let state = use_app_state();
    let cur = current(state);
    let lines = sentences(state, cur);
    let meta = Signal::derive(move || {
        if state.stale.get() && cur.with(Option::is_some) {
            "for the last run".to_string()
        } else {
            cur.with(|c| c.as_ref().map(|c| format!("test #{}", c.index + 1)).unwrap_or_default())
        }
    });
    view! {
        <RailSection title="Explanation" panel="explain" meta=meta>
            <StaleDim>
                {move || match cur.get() {
                    Some(c) => body(state, &c, &lines.get()),
                    None => no_trace(state).into_any(),
                }}
            </StaleDim>
        </RailSection>
    }
}

fn no_trace(state: AppState) -> impl IntoView {
    move || {
        let text = match state.run.with(|r| r.phase.clone()) {
            RunPhase::Idle => "Run the parser to see an explanation.",
            RunPhase::Booting { .. } | RunPhase::Compiling | RunPhase::Running => {
                "Running the parser\u{2026}"
            }
            RunPhase::Done(RunResult::Compile(_) | RunResult::Rejected(_)) => "The parser did not compile.",
            RunPhase::Done(_) => "The last run did not produce a trace.",
        };
        view! { <p class="p101-empty">{text}</p> }
    }
}

fn body(state: AppState, c: &Arc<Current>, lines: &[Sentence]) -> AnyView {
    if lines.is_empty() {
        return view! { <p class="p101-empty">"Nothing to explain for this test string."</p> }.into_any();
    }
    let items: Vec<AnyView> = lines.iter().map(|s| sentence(state, c, s)).collect();
    view! {
        <ul class="p101-list" aria-label="Explanation">{items}</ul>
        <p class="p101-hint">
            "Generated from the trace. Hover a sentence to see its range in the test string; \
             click to select its span or open its step in the debugger."
        </p>
    }
    .into_any()
}

fn sentence(state: AppState, c: &Arc<Current>, s: &Sentence) -> AnyView {
    let range = (s.from, s.to);
    let node = s.node;
    let path = s.path.clone();
    let level = s.level;
    let acts = path.is_some() || node.is_some();
    let c2 = Arc::clone(c);
    let activate = move || {
        if let Some(p) = path.clone() {
            state.selected_span.set(Some(p));
        } else if let Some(id) = node {
            open_node(state, &c2, id, false);
        }
    };
    let on_key = {
        let activate = activate.clone();
        move |e: leptos::ev::KeyboardEvent| {
            if e.key() == "Enter" || e.key() == " " {
                e.prevent_default();
                activate();
            }
        }
    };
    // The sentences of the node under the pointer elsewhere (a debugger row,
    // a chain link) are tinted too.
    let lit = move || {
        node.is_some() && state.hovered_range.with(|h| h.as_ref().is_some_and(|&(_, _, n)| n == node))
    };
    let weight = if level == 0 { "font-weight: var(--p101-weight-bold);" } else { "" };
    view! {
        <li
            class="p101-list-item"
            tabindex="0"
            data-rule=s.rule
            style=move || {
                format!(
                    "align-items: baseline; padding-inline-start: calc(var(--p101-space-3) + {level} * var(--p101-space-5)); \
                     cursor: {}; {weight}{}",
                    if acts { "pointer" } else { "default" },
                    if lit() { " background: var(--p101-surface-3);" } else { "" },
                )
            }
            on:mouseenter=move |_| hover(state, Some(range), node)
            on:mouseleave=move |_| hover(state, None, None)
            on:focus=move |_| hover(state, Some(range), node)
            on:blur=move |_| hover(state, None, None)
            on:click=move |_| activate()
            on:keydown=on_key
        >
            <span dir="auto">{parts_view(&s.parts)}</span>
            <span class="p101-list-item-meta" aria-hidden="true">{s.rule}</span>
        </li>
    }
    .into_any()
}
