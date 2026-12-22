//! The debugger (agent D), in the main column in Debugger mode: the attempt
//! log as a flat indented timeline (docs/interface.md, 2.3), the controls
//! (first, previous, next, last, play, a scrubber; step over and out; the
//! next backtrack; the error step), the keys, and a step card with the
//! open labels and the test string at that step: the cursor, the progress
//! of the innermost open label and the event's subject (2.4). The step is
//! `debug_step`, so the test-string editor shows the same cursor through
//! `test_string_marks`.

use super::analysis::{Current, claim_step, current, hover, parts_view, tag_view};
use super::aria_level;
use super::windowed::{self, View};
use crate::derive::{self, NodeKind, Outcome, ROOT};
use crate::state::{AppState, RunPhase, RunResult, use_app_state};
use crate::viewport;
use leptos::ev::KeyboardEvent;
use leptos::prelude::*;
use std::sync::Arc;
use std::time::Duration;
use trace_contract::Event;
use wasm_bindgen::JsCast;

/// Playback speeds, milliseconds per step.
const SPEEDS: [(u64, &str); 3] = [(600, "slow"), (250, "normal"), (80, "fast")];

/// The debugger.
#[component]
pub fn DebuggerPanel() -> impl IntoView {
    let state = use_app_state();
    let cur = current(state);
    let show_tokens = RwSignal::new(true);
    let speed = RwSignal::new(250u64);
    let playing = RwSignal::new(false);
    let timer: StoredValue<Option<IntervalHandle>> = StoredValue::new(None);

    // A new example opens at its first step, or at the error for a failure.
    Effect::new(move |_| {
        let Some(c) = cur.get() else { return };
        let valid = state.debug_step.get_untracked().is_some_and(|s| s < c.example.attempts.len());
        if !claim_step(&c) || !valid {
            let start = if c.example.attempts.is_empty() { None } else { Some(c.error_step.unwrap_or(0)) };
            state.debug_step.set(start);
        }
    });

    // The visible rows: event indices, token events only when asked.
    let rows = Memo::new(move |_| {
        let tok = show_tokens.get();
        cur.with(|c| {
            c.as_ref().map_or_else(Vec::new, |c| {
                (0..c.example.attempts.len()).filter(|&i| tok || !c.example.attempts[i].token).collect()
            })
        })
    });

    let stop = move || {
        timer.update_value(|t| {
            if let Some(h) = t.take() {
                h.clear();
            }
        });
        playing.set(false);
    };
    on_cleanup(stop);

    let nav = Nav { state, rows, cur };
    let toggle_play = move || {
        if playing.get_untracked() {
            stop();
            return;
        }
        if nav.at_last_untracked() {
            nav.first();
        }
        let tick = move || {
            if !nav.next() {
                stop();
            }
        };
        if let Ok(h) = set_interval_with_handle(tick, Duration::from_millis(speed.get_untracked())) {
            timer.set_value(Some(h));
            playing.set(true);
        }
    };

    let on_key = move |e: KeyboardEvent| {
        let in_field = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| el.closest("input, select, button").ok().flatten().is_some());
        let key = e.key();
        if in_field {
            return;
        }
        let shift = e.shift_key();
        match key.as_str() {
            "ArrowRight" if shift => nav.over(),
            "ArrowRight" | "ArrowDown" | "j" => nav.next(),
            "ArrowUp" if shift => nav.out(),
            "ArrowLeft" | "ArrowUp" | "k" => nav.prev(),
            "Home" => nav.first(),
            "End" => nav.last(),
            "b" => nav.backtrack(true),
            "B" => nav.backtrack(false),
            "e" => nav.error(),
            " " => {
                toggle_play();
                true
            }
            _ => return,
        };
        e.prevent_default();
        if key != " " {
            stop();
        }
    };

    let bar = "flex: none; display: flex; flex-wrap: wrap; align-items: center; gap: var(--p101-space-2); \
               padding: var(--p101-space-2) var(--p101-space-4)";
    let body = move || {
        let Some(c) = cur.get() else {
            return no_trace(state).into_any();
        };
        if c.example.attempts.is_empty() {
            let text = if c.example.status == trace_contract::Status::Exception {
                "No events: the parser threw an exception during the parse, and its trace was lost."
            } else {
                "No events were recorded."
            };
            return view! { <p class="p101-empty">{text}</p> }.into_any();
        }
        let len = c.example.attempts.len();
        let c_rows = Arc::clone(&c);
        let c_card = Arc::clone(&c);
        let has_error = c.error_step.is_some();
        view! {
            <Show when=move || state.stale.get()>
                <p class="p101-hint" role="note" style="padding: var(--p101-space-2) var(--p101-space-4) 0">
                    "Showing the last run; a newer one is on its way."
                </p>
            </Show>
            <div style=bar role="toolbar" aria-label="Step controls">
                <button
                    class="p101-btn p101-btn--sm"
                    type="button"
                    title="First step (Home)"
                    disabled=move || nav.at_first()
                    on:click=move |_| {
                        stop();
                        nav.first();
                    }
                >
                    "\u{23ee} First"
                </button>
                <button
                    class="p101-btn p101-btn--sm"
                    type="button"
                    title="Previous step (\u{2190})"
                    disabled=move || nav.at_first()
                    on:click=move |_| {
                        stop();
                        nav.prev();
                    }
                >
                    "\u{25c2} Prev"
                </button>
                <button
                    class="p101-btn p101-btn--sm p101-btn--primary"
                    type="button"
                    aria-pressed=move || playing.get().to_string()
                    title="Play or pause (Space)"
                    on:click=move |_| toggle_play()
                >
                    {move || if playing.get() { "\u{275a}\u{275a} Pause" } else { "\u{25b6} Play" }}
                </button>
                <button
                    class="p101-btn p101-btn--sm"
                    type="button"
                    title="Next step (\u{2192})"
                    disabled=move || nav.at_last()
                    on:click=move |_| {
                        stop();
                        nav.next();
                    }
                >
                    "Next \u{25b8}"
                </button>
                <button
                    class="p101-btn p101-btn--sm"
                    type="button"
                    title="Last step (End)"
                    disabled=move || nav.at_last()
                    on:click=move |_| {
                        stop();
                        nav.last();
                    }
                >
                    "Last \u{23ed}"
                </button>
                <span class="p101-label" style="margin-inline-start: var(--p101-space-3)">
                    {move || format!("step {} / {len}", state.debug_step.get().map_or(0, |s| s + 1))}
                </span>
                <label
                    class="p101-label"
                    style="display: inline-flex; align-items: center; gap: var(--p101-space-1); margin-inline-start: auto"
                >
                    "speed"
                    <select
                        class="p101-select"
                        style="width: auto; height: 24px"
                        on:change=move |e| {
                            stop();
                            speed.set(event_target_value(&e).parse().unwrap_or(250));
                        }
                    >
                        {SPEEDS
                            .iter()
                            .map(|&(ms, name)| {
                                view! {
                                    <option value=ms.to_string() selected=ms == speed.get_untracked()>
                                        {name}
                                    </option>
                                }
                            })
                            .collect_view()}
                    </select>
                </label>
            </div>
            <div style=format!("{bar}; padding-top: 0")>
                <input
                    type="range"
                    min="0"
                    max=(len - 1).to_string()
                    style="flex: 1; min-width: 8rem"
                    aria-label="Step"
                    prop:value=move || state.debug_step.get().unwrap_or(0).to_string()
                    on:input=move |e| {
                        stop();
                        nav.step_to(event_target_value(&e).parse().unwrap_or(0));
                    }
                />
                <button
                    class="p101-btn p101-btn--sm p101-btn--ghost"
                    type="button"
                    title="Step over (Shift+\u{2192})"
                    on:click=move |_| {
                        stop();
                        nav.over();
                    }
                >
                    "Over"
                </button>
                <button
                    class="p101-btn p101-btn--sm p101-btn--ghost"
                    type="button"
                    title="Step out (Shift+\u{2191})"
                    on:click=move |_| {
                        stop();
                        nav.out();
                    }
                >
                    "Out"
                </button>
                <button
                    class="p101-btn p101-btn--sm p101-btn--ghost"
                    type="button"
                    title="Next backtrack (b; Shift+B goes back)"
                    on:click=move |_| {
                        stop();
                        nav.backtrack(true);
                    }
                >
                    "Next backtrack"
                </button>
                <button
                    class="p101-btn p101-btn--sm p101-btn--ghost"
                    type="button"
                    title="The step where the error became final (e)"
                    disabled=!has_error
                    on:click=move |_| {
                        stop();
                        nav.error();
                    }
                >
                    "Error step"
                </button>
                <label
                    class="p101-label"
                    style="display: inline-flex; align-items: center; gap: var(--p101-space-1)"
                >
                    <input
                        type="checkbox"
                        prop:checked=move || show_tokens.get()
                        on:change=move |e| show_tokens.set(event_target_checked(&e))
                    />
                    "token events"
                </label>
            </div>
            {step_card(state, c_card, playing)}
            <div
                tabindex="0"
                aria-label="Attempt timeline. Arrow keys step, Space plays."
                style="position: relative; flex: 1 1 auto; min-height: 8rem; overflow: auto; border-top: var(--p101-hairline)"
                on:mouseleave=move |_| hover(state, None, None)
            >
                {timeline(state, c_rows, rows)}
                {c.example.truncated.then(|| truncated_banner(&c))}
            </div>
            <p class="p101-hint" style="flex: none; margin: 0; padding: var(--p101-space-2) var(--p101-space-4)">
                "Keys: \u{2190} \u{2192} step, Shift+\u{2192} over, Shift+\u{2191} out, Home and End, \
                 Space plays, b and B backtrack, e the error."
            </p>
        }
        .into_any()
    };

    view! {
        <section
            class="p101-panel"
            data-panel="debugger"
            aria-label="Debugger"
            style="flex: 1 0 26rem"
            on:keydown=on_key
        >
            <header class="p101-panel-header">
                <h2 class="p101-panel-title">"Debugger"</h2>
                <span class="p101-panel-meta">
                    {move || cur.with(|c| c.as_ref().map(|c| format!("test #{}", c.index + 1)))}
                </span>
            </header>
            <div
                class="p101-panel-body"
                data-stale=move || state.stale.get().then_some("true")
                aria-busy=move || state.stale.get().then_some("true")
                style=move || {
                    format!(
                        "display: flex; flex-direction: column; flex: 1; overflow: hidden; transition: opacity 120ms{}",
                        if state.stale.get() { "; opacity: 0.55" } else { "" },
                    )
                }
            >
                {body}
            </div>
        </section>
    }
}

/// Moving through the visible rows.
#[derive(Clone, Copy)]
struct Nav {
    state: AppState,
    rows: Memo<Vec<usize>>,
    cur: Memo<Option<Arc<Current>>>,
}

impl Nav {
    fn step(self) -> Option<usize> {
        self.state.debug_step.get_untracked()
    }

    fn at_first(self) -> bool {
        let s = self.state.debug_step.get();
        self.rows.with(|r| r.first().is_none_or(|&f| s.is_none_or(|s| s <= f)))
    }

    fn at_last(self) -> bool {
        let s = self.state.debug_step.get();
        self.rows.with(|r| r.last().is_none_or(|&l| s.is_some_and(|s| s >= l)))
    }

    fn at_last_untracked(self) -> bool {
        let s = self.step();
        self.rows.with_untracked(|r| r.last().is_none_or(|&l| s.is_some_and(|s| s >= l)))
    }

    /// Goes to row `k` (clamped); whether the step changed.
    fn go(self, k: isize) -> bool {
        let to = self.rows.with_untracked(|r| {
            let last = r.len().checked_sub(1)?;
            r.get(usize::try_from(k.max(0)).unwrap_or(0).min(last)).copied()
        });
        let changed = to.is_some() && to != self.step();
        if changed {
            self.state.debug_step.set(to);
        }
        changed
    }

    fn here(self) -> Result<usize, usize> {
        let s = self.step().unwrap_or(0);
        self.rows.with_untracked(|r| r.binary_search(&s))
    }

    fn next(self) -> bool {
        match self.here() {
            Ok(r) => self.go(r.cast_signed() + 1),
            Err(r) => self.go(r.cast_signed()),
        }
    }

    fn prev(self) -> bool {
        match self.here() {
            Ok(r) | Err(r) => self.go(r.cast_signed() - 1),
        }
    }

    fn first(self) -> bool {
        self.go(0)
    }

    fn last(self) -> bool {
        self.go(isize::MAX)
    }

    /// The first visible row at or after event `i`.
    fn step_to(self, i: usize) -> bool {
        let k = self.rows.with_untracked(|r| r.partition_point(|&x| x < i));
        self.go(k.cast_signed())
    }

    /// Past the current label's events, to its close.
    fn over(self) -> bool {
        let Some(s) = self.step() else { return false };
        let close = self.cur.with_untracked(|c| {
            let c = c.as_ref()?;
            let n = c.tree.node(*c.tree.of_event.get(s)?);
            (c.example.attempts.get(s)?.ev == Event::Enter).then_some(n.close).flatten()
        });
        match close {
            Some(close) => self.step_to(close),
            None => self.next(),
        }
    }

    /// To the close of the label around the current event.
    fn out(self) -> bool {
        let Some(s) = self.step() else { return false };
        let target = self.cur.with_untracked(|c| {
            let c = c.as_ref()?;
            let n = c.tree.node(*c.tree.of_event.get(s)?);
            let p = n.parent.filter(|&p| p != ROOT)?;
            Some(c.tree.node(p).close.unwrap_or(c.example.attempts.len() - 1))
        });
        match target {
            Some(t) => self.step_to(t),
            None => self.last(),
        }
    }

    /// To the next (or previous) fail-consumed, rewind or commit.
    fn backtrack(self, forward: bool) -> bool {
        let Some(s) = self.step() else { return false };
        let found = self.cur.with_untracked(|c| {
            let c = c.as_ref()?;
            let is_bt = |i: usize| {
                matches!(c.example.attempts[i].ev, Event::FailConsumed | Event::Rewind | Event::Commit)
            };
            self.rows.with_untracked(|r| {
                if forward {
                    r.iter().copied().find(|&i| i > s && is_bt(i))
                } else {
                    r.iter().rev().copied().find(|&i| i < s && is_bt(i))
                }
            })
        });
        if found.is_some() {
            self.state.debug_step.set(found);
        }
        found.is_some()
    }

    fn error(self) -> bool {
        match self.cur.with_untracked(|c| c.as_ref().and_then(|c| c.error_step)) {
            Some(e) => self.step_to(e),
            None => false,
        }
    }
}

fn no_trace(state: AppState) -> impl IntoView {
    move || {
        let text = match state.run.with(|r| r.phase.clone()) {
            RunPhase::Done(RunResult::Compile(_) | RunResult::Rejected(_)) => {
                "The parser did not compile; nothing to step through."
            }
            RunPhase::Booting { .. } | RunPhase::Compiling | RunPhase::Running => {
                "Running the parser\u{2026}"
            }
            RunPhase::Done(RunResult::Trace(_)) | RunPhase::Idle => "Run the parser to record a trace.",
            RunPhase::Done(_) => "The last run did not produce a trace.",
        };
        view! { <p class="p101-empty">{text}</p> }
    }
}

/// A timeline row's height, px: the badge (18px) and the padding.
const ROW_H: f64 = 26.0;

/// The timeline: one row per visible event, indented by depth. Only the rows
/// in view are in the DOM (`windowed`), so a step updates the few rows drawn
/// and opening a 50,000-event log draws a screenful.
fn timeline(state: AppState, c: Arc<Current>, rows: Memo<Vec<usize>>) -> impl IntoView {
    let tree = NodeRef::<leptos::html::Ul>::new();
    let view = View::watch(tree, |ul| ul.parent_element()?.dyn_into().ok());
    let positions = {
        let c = Arc::clone(&c);
        Memo::new(move |_| {
            rows.with(|r| {
                let depth = |i: usize| usize::try_from(c.example.attempts[i].depth).unwrap_or(usize::MAX);
                let levels: Vec<usize> = r.iter().map(|&i| depth(i)).collect();
                viewport::tree_positions(&levels)
            })
        })
    };
    let win = view.rows(ROW_H, move || rows.with(Vec::len));
    let each = move || {
        let w = win.get();
        rows.with(|r| (w.start.min(r.len())..w.end.min(r.len())).map(|k| (k, r[k])).collect::<Vec<_>>())
    };

    // Keep the current row in view (block: nearest), measured after the
    // step's layout: the step card above can change height. The frame is
    // cancelled when the step changes again or the timeline is rebuilt (a
    // new `cur`, on every edit of the test string): it reads signals that
    // die with the timeline, and reading a dead signal panics.
    Effect::new(move |_| {
        let step = state.debug_step.get();
        let Some((k, len)) = rows.with(|r| Some((r.binary_search(&step?).ok()?, r.len()))) else { return };
        let frame = request_animation_frame_with_handle(move || {
            let Some(ul) = tree.get_untracked() else { return };
            let Some(box_) = ul.parent_element().and_then(|b| b.dyn_into::<web_sys::HtmlElement>().ok())
            else {
                return;
            };
            // On the last row, show what follows it too (the cap banner).
            if k + 1 == len {
                box_.set_scroll_top(box_.scroll_height());
                view.measure(&ul, &box_);
                return;
            }
            view.measure(&ul, &box_);
            let (top, height) = (view.top.get_untracked(), view.height.get_untracked());
            if let Some(to) = viewport::reveal(top, height, ROW_H, k) {
                box_.set_scroll_top(box_.scroll_top() + (to - top).round() as i32);
                view.top.set(to);
            }
        });
        if let Ok(frame) = frame {
            on_cleanup(move || frame.cancel());
        }
    });

    view! {
        <ul
            class="p101-list p101-windowed"
            role="tree"
            aria-label="Attempt timeline"
            node_ref=tree
            style=move || windowed::list_style(rows.with(Vec::len), ROW_H)
        >
            <For each=each key=|&p| p children=move |(k, i)| row(state, &c, k, i, positions) />
        </ul>
    }
}

/// Timeline row `k`, event `i`.
fn row(state: AppState, c: &Current, k: usize, i: usize, positions: Memo<Vec<(usize, usize)>>) -> AnyView {
    let e = &c.example;
    let a = &e.attempts[i];
    let node_id = c.tree.of_event[i];
    let n = c.tree.node(node_id);
    let open = a.ev == Event::Enter && n.outcome == Some(Outcome::Open);
    let (glyph, word) = derive::outcome_tag(a.ev, open);
    let status = if open { Some("warn") } else { derive::tone_status(a.ev) };
    let range = derive::event_range(a);
    let summary = derive::row_summary(e, &c.tree, &c.cps, i);
    let label = if a.label.is_empty() { "(top level)".to_string() } else { a.label.clone() };
    let label_view = if a.token {
        view! { <code dir="auto">{derive::unshow(&label)}</code> }.into_any()
    } else {
        view! { <bdi>{label.clone()}</bdi> }.into_any()
    };
    let (from, to) = n.range();
    let depth = a.depth;
    let aria = format!("step {}: {word} {label} {range}", i + 1);
    let guides = format!(
        "flex: none; width: calc({depth} * var(--p101-space-5)); align-self: stretch; \
         background: repeating-linear-gradient(to right, var(--p101-border) 0 1px, \
         transparent 1px var(--p101-space-5))"
    );
    let weight = if n.kind == NodeKind::Token { "" } else { "font-weight: var(--p101-weight-medium)" };
    let place = move |f: fn((usize, usize)) -> usize| positions.with(|p| p.get(k).map(|&x| f(x)));
    view! {
        <li
            class="p101-list-item"
            role="treeitem"
            aria-selected=move || (state.debug_step.get() == Some(i)).to_string()
            aria-posinset=move || place(|p| p.0)
            aria-setsize=move || place(|p| p.1)
            aria-label=aria
            style=format!(
                "{}; border-radius: 0; padding-block: var(--p101-space-1); font-size: var(--p101-text-sm)",
                windowed::row_top(k, ROW_H),
            )
            on:click=move |_| state.debug_step.set(Some(i))
            on:mouseenter=move |_| hover(state, Some((from, to)), Some(node_id))
        >
            <span
                class="p101-hint"
                style="flex: none; width: 3.5em; text-align: end; font-family: var(--p101-font-mono)"
            >
                {(i + 1).to_string()}
            </span>
            <span aria-hidden="true" style=guides></span>
            {tag_view(status, glyph, word)}
            <span style=weight>{label_view}</span>
            <span class="p101-tree-range">{range}</span>
            <span
                class="p101-hint"
                dir="auto"
                style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0"
            >
                {summary}
            </span>
        </li>
    }
    .add_any_attr(aria_level(u64::from(depth)))
    .into_any()
}

/// The banner under a log cut at its cap.
fn truncated_banner(c: &Current) -> impl IntoView + use<> {
    let open = c.tree.open_count();
    let n = c.example.attempts.len();
    let labels = if open == 1 { "label is" } else { "labels are" };
    view! {
        <div
            class="p101-banner"
            data-status="warn"
            role="note"
            style="margin: var(--p101-space-3) var(--p101-space-4)"
        >
            <p class="p101-banner-title">{format!("The log stops at its cap ({n} events).")}</p>
            {format!(
                "Nothing after this point was recorded: {open} {labels} still open and show no outcome. \
                 The result and the error are complete. Raise the trace cap in the run options to see the rest."
            )}
        </div>
    }
}

/// The step card: what happened, the test string at this step and the open
/// labels.
fn step_card(state: AppState, c: Arc<Current>, playing: RwSignal<bool>) -> impl IntoView {
    move || {
        let Some(i) = state.debug_step.get().filter(|&i| i < c.example.attempts.len()) else {
            return view! { <p class="p101-hint" style="padding: 0 var(--p101-space-4)">"No step."</p> }
                .into_any();
        };
        let e = &c.example;
        let a = &e.attempts[i];
        let v = derive::step_view(&c.tree, &e.attempts, i);
        let n = c.tree.node(c.tree.of_event[i]);
        let open = a.ev == Event::Enter && n.outcome == Some(Outcome::Open);
        let (glyph, word) = derive::outcome_tag(a.ev, open);
        let status = if open { Some("warn") } else { derive::tone_status(a.ev) };
        let crumbs: Vec<AnyView> = v
            .open
            .iter()
            .enumerate()
            .map(|(j, &o)| {
                let on = c.tree.node(o);
                let enter = on.enter;
                view! {
                    {(j > 0).then(|| view! { <span class="p101-crumb-sep" aria-hidden="true">"\u{203a}"</span> })}
                    <button
                        class="p101-crumb"
                        type="button"
                        aria-current=(j + 1 == v.open.len()).then_some("true")
                        title=format!("Go to where {} started", on.label)
                        on:click=move |_| state.debug_step.set(enter)
                    >
                        <bdi>{on.label.clone()}</bdi>
                    </button>
                }
                .into_any()
            })
            .collect();
        let last_capped = e.truncated && i + 1 == e.attempts.len();
        view! {
            <div
                class="p101-banner"
                style="flex: none; margin: var(--p101-space-2) var(--p101-space-4); padding: 0; overflow: hidden"
                aria-live=move || if playing.get() { "off" } else { "polite" }
            >
                <p style="margin: 0; padding: var(--p101-space-3) var(--p101-space-4)">
                    {tag_view(status, glyph, word)}
                    " "
                    {parts_view(&derive::step_sentence(e, i))}
                </p>
                {strip(&c, &v, a.ev)}
                <nav class="p101-crumbs" aria-label="Open labels">
                    <span class="p101-label">"Open:"</span>
                    {if crumbs.is_empty() {
                        view! { <span class="p101-hint">"nothing (top level)"</span> }.into_any()
                    } else {
                        crumbs.into_any()
                    }}
                    <span class="p101-crumbs-range">
                        {format!("cursor at {}", v.pos)}
                        {last_capped
                            .then(|| view! { <strong>" \u{b7} last recorded event (cap reached)"</strong> })}
                    </span>
                </nav>
            </div>
        }
        .into_any()
    }
}

/// The test string at a step: the progress of the innermost open label
/// tinted, the event's subject underlined in its tone (not for enter and
/// fail-empty), and a bar at the cursor.
fn strip(c: &Current, v: &derive::StepView, ev: Event) -> AnyView {
    let cps = &c.cps;
    let len = cps.len() as u64;
    let pos = v.pos.min(len);
    let progress = v.progress.filter(|&(a, b)| b > a);
    let subject = (!matches!(ev, Event::Enter | Event::FailEmpty) && v.subject.to > v.subject.from)
        .then_some((v.subject.from, v.subject.to));
    let tone = derive::tone_token(ev);
    let mut cuts = vec![0, len, pos];
    for (a, b) in [progress, subject].into_iter().flatten() {
        cuts.extend([a.min(len), b.min(len)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut parts: Vec<AnyView> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a == pos {
            parts.push(cursor_view());
        }
        let text: String = cps[a as usize..b as usize].iter().collect();
        let mut style = String::new();
        if progress.is_some_and(|(x, y)| x <= a && b <= y) {
            style.push_str("background: var(--p101-accent-soft);");
        }
        if subject.is_some_and(|(x, y)| x <= a && b <= y) {
            style.push_str(&format!(
                "text-decoration: underline 2px var({tone}); text-underline-offset: 3px; \
                 text-decoration-skip-ink: none;"
            ));
        }
        parts.push(if style.is_empty() {
            text.into_any()
        } else {
            view! { <span style=style>{text}</span> }.into_any()
        });
    }
    if pos == len {
        parts.push(cursor_view());
        parts.push(view! { <span class="p101-hint">" end of input"</span> }.into_any());
    }
    view! {
        <div class="p101-teststring" style="background: var(--p101-surface); border-top: var(--p101-hairline)">
            <div
                class="p101-teststring-layer"
                dir="auto"
                style="padding: var(--p101-space-3) var(--p101-space-4); font-size: var(--p101-text-md)"
                aria-label=format!("The test string, the cursor at {pos}")
            >
                {parts}
            </div>
        </div>
    }
    .into_any()
}

/// A bar before the character at the cursor, in the accent colour.
fn cursor_view() -> AnyView {
    view! {
        <span class="p101-error-at" aria-hidden="true" style="--p101-error-mark: var(--p101-accent); --p101-span-border: var(--p101-accent)"></span>
    }
    .into_any()
}
