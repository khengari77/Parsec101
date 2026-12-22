//! The explanation, a rail section (agent D): the sentences of
//! `derive::explain` for the selected example (docs/interface.md, section 5).
//! Hovering or focusing a sentence highlights its range in the test string;
//! a click selects its span or opens its step in the debugger.

use super::analysis::{Current, StaleDim, current, hover, open_node, parts_view, sentences};
use super::windowed::{self, View};
use crate::derive::Sentence;
use crate::layout::RailSection;
use crate::state::{AppState, RunPhase, RunResult, use_app_state};
use crate::viewport::Heights;
use leptos::prelude::*;
use std::ops::Range;
use std::sync::Arc;
use wasm_bindgen::JsCast;

/// The explanation.
#[component]
pub fn ExplainPanel() -> impl IntoView {
    let state = use_app_state();
    let cur = current(state);
    let lines = sentences(state);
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
                    Some(c) => body(state, &c, lines.get()),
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

/// A sentence's height before any is measured: one line of text.
const GUESS_H: f64 = 36.0;

/// The sentences, one per span of a long trace (tens of thousands): only
/// those in view of the rail are in the DOM. They wrap, so each drawn one's
/// height is measured and the rest are guessed (`viewport::Heights`); the
/// padding above and below the drawn ones stands for the rest.
fn body(state: AppState, c: &Arc<Current>, lines: Vec<Sentence>) -> AnyView {
    if lines.is_empty() {
        return view! { <p class="p101-empty">"Nothing to explain for this test string."</p> }.into_any();
    }
    let heights = RwSignal::new(Heights::new(lines.len(), GUESS_H));
    let list = NodeRef::<leptos::html::Ul>::new();
    let view = View::watch(list, |ul| ul.closest(".p101-right-rail").ok().flatten()?.dyn_into().ok());
    let win = Memo::new(move |_| {
        let (top, height) = (view.top.get(), view.height.get());
        heights.with(|h| h.visible(top, height, windowed::OVERSCAN))
    });
    // After the drawn sentences are laid out, and again when the list is
    // scrolled or resized (a narrower rail wraps them more). The frame is
    // cancelled when the effect runs again or `body` is rebuilt (a new
    // `cur`, on every edit of the test string): it reads signals that die
    // with `body`, and reading a dead signal panics.
    Effect::new(move || {
        win.track();
        view.top.track();
        let frame = request_animation_frame_with_handle(move || {
            let Some(ul) = list.get_untracked() else { return };
            let kids = ul.children();
            let drawn = (0..kids.length()).filter_map(|i| {
                let li: web_sys::HtmlElement = kids.item(i)?.dyn_into().ok()?;
                Some((li.dataset().get("k")?.parse().ok()?, f64::from(li.offset_height())))
            });
            let drawn: Vec<(usize, f64)> = drawn.collect();
            let rows = drawn.first().zip(drawn.last()).map(|(a, b)| a.0..b.0 + 1);
            // The sentence at the top of the view stays where it is when the
            // ones above it, guessed or measured, change height; otherwise a
            // long jump down lands somewhere else once the list's length is
            // re-guessed. The browser's own scroll anchoring does not act on
            // a change to the list's padding.
            let top = view.top.get_untracked();
            let (k, was) = heights.with_untracked(|h| {
                let k = h.visible(top, 0.0, 0).start;
                (k, h.top(k))
            });
            heights.maybe_update(|h| h.measure(drawn));
            let moved = heights.with_untracked(|h| h.top(k)) - was;
            if moved != 0.0
                && top > 0.0
                && let Some(rows) = rows
                && let Some(rail) = ul.closest(".p101-right-rail").ok().flatten()
            {
                // The new padding first, for the rows drawn now: `pad` reaches
                // the DOM only in a later effect, and against the old, shorter
                // list a scroll down near its end is cut short.
                let _ = ul.set_attribute("style", &heights.with_untracked(|h| padding(h, rows)));
                rail.scroll_by_with_x_and_y(0.0, moved);
            }
        });
        if let Ok(frame) = frame {
            on_cleanup(move || frame.cancel());
        }
    });
    let pad = move || {
        let w = win.get();
        heights.with(|h| padding(h, w))
    };
    let (lines, c) = (Arc::new(lines), Arc::clone(c));
    let children = move |k: usize| sentence(state, &c, &lines[k], k);
    view! {
        <ul class="p101-list" aria-label="Explanation" node_ref=list style=pad>
            <For each=move || win.get() key=|&k| k children=children />
        </ul>
        <p class="p101-hint">
            "Generated from the trace. Hover a sentence to see its range in the test string; \
             click to select its span or open its step in the debugger."
        </p>
    }
    .into_any()
}

/// The list's style while `rows` are drawn: padding for the rest.
fn padding(h: &Heights, rows: Range<usize>) -> String {
    let (top, end) = (h.top(rows.start), h.top(rows.end));
    format!("padding-block: {top}px {}px", h.top(usize::MAX) - end)
}

/// Sentence `k`, `s`.
fn sentence(state: AppState, c: &Arc<Current>, s: &Sentence, k: usize) -> AnyView {
    let range = (s.from, s.to);
    let node = s.node;
    let span = s.span;
    let level = s.level;
    let acts = span.is_some() || node.is_some();
    let c2 = Arc::clone(c);
    let activate = move || {
        if let Some(p) = span {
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
            data-k=k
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
