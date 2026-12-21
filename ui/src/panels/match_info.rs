//! Match information, a rail section (agent D): the facts of the selected
//! example, its span tree and its value, as in `ui/design/prototype.html`.
//! A tree row selects its span (`selected_span`) on click and hovers it
//! (`hovered_span`) under the pointer; the test string mirrors both.

use super::analysis::{Current, StaleDim, current};
use super::windowed::{self, View};
use crate::derive::{self, FlatSpan, SpanId};
use crate::layout::RailSection;
use crate::state::{AppState, RunPhase, RunResult, use_app_state};
use crate::{verdict, viewport};
use leptos::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use trace_contract::Status;
use wasm_bindgen::JsCast;

/// Match information.
#[component]
pub fn MatchInfoPanel() -> impl IntoView {
    let state = use_app_state();
    let cur = current(state);
    let meta = Signal::derive(move || {
        cur.with(|c| c.as_ref().map(|c| format!("test #{}", c.index + 1)).unwrap_or_default())
    });
    view! {
        <RailSection title="Match information" panel="match-info" meta=meta>
            <StaleDim>
            {move || match cur.get() {
                Some(c) => body(state, c).into_any(),
                None => no_trace(state).into_any(),
            }}
            </StaleDim>
        </RailSection>
    }
}

/// What to say before there is a trace.
pub fn no_trace(state: AppState) -> impl IntoView {
    move || {
        let text = match state.run.with(|r| r.phase.clone()) {
            RunPhase::Idle => "Run the parser to see what matched.",
            RunPhase::Booting { .. } | RunPhase::Compiling | RunPhase::Running => {
                "Running the parser\u{2026}"
            }
            RunPhase::Done(RunResult::Compile(_) | RunResult::Rejected(_)) => {
                "The parser did not compile, so there is nothing to show."
            }
            RunPhase::Done(_) => "The last run did not produce a trace.",
        };
        view! { <p class="p101-empty">{text}</p> }
    }
}

fn body(state: AppState, c: Arc<Current>) -> impl IntoView {
    let e = &c.example;
    let s = derive::summary(e);
    let ok = s.status == Status::Ok;
    let flat = derive::flatten_spans(&e.spans);
    let limit = state.trace_run.with_untracked(|r| r.limit).unwrap_or(verdict::DEFAULT_LIMIT);
    let value = e.value.clone().unwrap_or_default();
    let cut = ok && verdict::is_cut(&value, Some(limit));
    let stopped = ok && e.consumed < s.length;
    let consumed = e.consumed;
    let value_view = if ok {
        view! {
            <pre class="p101-value" dir="auto">{value}</pre>
            {cut.then(|| view! {
                <p class="p101-hint">
                    {format!("Cut at the run's print limit ({limit} characters), so the end is unknown.")}
                </p>
            })}
            {stopped.then(|| view! {
                <p class="p101-hint">
                    {format!("It stopped at {consumed} and left the rest unread; end the parser with ")}
                    <code>"<* eof"</code>
                    " if the whole input should match."
                </p>
            })}
        }
        .into_any()
    } else if s.status == Status::Exception {
        view! { <p class="p101-hint">"None: the parser threw an exception. It is under Error."</p> }
            .into_any()
    } else {
        let at = e.error.as_ref().map(|x| x.offset).unwrap_or(consumed);
        view! {
            <p class="p101-hint">{format!("None: the parse failed at {at}. The error is below.")}</p>
        }
        .into_any()
    };
    let shown = s.spans - s.hidden_spans;
    view! {
        <dl class="p101-facts">
            <dt>"status"</dt>
            <dd>
                <span class="p101-badge" data-status=if ok { "ok" } else { "fail" }>
                    {match s.status {
                        Status::Ok => "ok",
                        Status::Fail => "failed",
                        Status::Exception => "threw",
                    }}
                </span>
            </dd>
            <dt>"consumed"</dt>
            <dd>{format!("{} / {}", s.consumed, s.length)}</dd>
            <dt>"spans"</dt>
            <dd>
                {s.spans.to_string()}
                " "
                <span class="p101-hint">
                    {format!("({} empty or quiet, hidden)", s.hidden_spans)}
                </span>
            </dd>
            <dt>"attempts"</dt>
            <dd>{s.attempts.to_string()}</dd>
            <dt>"truncated"</dt>
            <dd>
                {if s.truncated {
                    view! { <span class="p101-badge" data-status="warn">"yes, at the cap"</span> }
                        .into_any()
                } else {
                    "no".into_any()
                }}
            </dd>
        </dl>
        <h3 class="p101-subhead">"Span tree"</h3>
        {if shown == 0 {
            view! { <p class="p101-hint">"No labelled span consumed input."</p> }.into_any()
        } else {
            span_tree(state, &c, flat).into_any()
        }}
        <h3 class="p101-subhead">"Value"</h3>
        {value_view}
    }
}

/// A span tree row's height, px (`.p101-tree-row`'s min-height).
const ROW_H: f64 = 24.0;

/// The shown spans as a tree; a hidden span's children move up to its
/// parent. The rows are one flat list with `aria-level`, so building it
/// never recurses however deep the spans go; a collapsed row leaves out the
/// rows under it. Only the rows in view of the rail are in the DOM
/// (`windowed`).
fn span_tree(state: AppState, c: &Arc<Current>, flat: Vec<FlatSpan>) -> impl IntoView {
    let rows = Arc::new(derive::tree_rows(&c.example.spans, &flat));
    let levels: Vec<usize> = rows.iter().map(|r| r.level).collect();
    let positions = Arc::new(viewport::tree_positions(&levels));
    let collapsed = RwSignal::new(HashSet::<SpanId>::new());
    let shown = {
        let rows = Arc::clone(&rows);
        Memo::new(move |_| {
            collapsed.with(|c| {
                let hidden = derive::hidden_rows(&rows, c);
                (0..rows.len()).filter(|&k| !hidden[k]).collect::<Vec<_>>()
            })
        })
    };
    let tree = NodeRef::<leptos::html::Ul>::new();
    let view = View::watch(tree, |ul| ul.closest(".p101-right-rail").ok().flatten()?.dyn_into().ok());
    let win = view.rows(ROW_H, move || shown.with(Vec::len));
    let each = move || {
        let w = win.get();
        shown.with(|s| (w.start.min(s.len())..w.end.min(s.len())).map(|j| (j, s[j])).collect::<Vec<_>>())
    };
    let (flat, c) = (Arc::new(flat), Arc::clone(c));
    let children = move |(j, k): (usize, usize)| {
        let r = &rows[k];
        row(state, &flat[r.id], r, j, positions[k], collapsed, &c.cps)
    };
    view! {
        <ul
            class="p101-tree p101-windowed"
            role="tree"
            aria-label="Span tree"
            node_ref=tree
            style=move || windowed::list_style(shown.with(Vec::len), ROW_H)
            on:mouseleave=move |_| state.hovered_span.set(None)
        >
            <For each=each key=|&p| p children=children />
        </ul>
    }
}

/// Span tree row `j` (of the rows drawn) for `f`; `place` its position
/// among its siblings and their count.
fn row(
    state: AppState,
    f: &FlatSpan,
    r: &derive::TreeRow,
    j: usize,
    place: (usize, usize),
    collapsed: RwSignal<HashSet<SpanId>>,
    cps: &[char],
) -> AnyView {
    let id = f.id;
    let has_kids = r.has_kids;
    let level = r.level;
    let is_collapsed = move || collapsed.with(|c| c.contains(&id));
    let expanded = move || has_kids.then(|| (!is_collapsed()).to_string());
    let selected = move || state.selected_span.with(|s| *s == Some(id)).to_string();
    let toggle = move |ev: leptos::ev::MouseEvent| {
        ev.stop_propagation();
        collapsed.update(|c| {
            if !c.remove(&id) {
                c.insert(id);
            }
        });
    };
    let glyph = move || {
        if !has_kids {
            ""
        } else if is_collapsed() {
            "\u{25b8}"
        } else {
            "\u{25be}"
        }
    };
    let select = move |_| state.selected_span.update(|s| *s = if *s == Some(id) { None } else { Some(id) });
    let range = derive::range_text(f.start, f.end);
    let title = format!("{} :: {range}", f.name);
    view! {
        <li
            role="treeitem"
            aria-expanded=expanded
            aria-selected=selected
            aria-posinset=place.0
            aria-setsize=place.1
            style=windowed::row_top(j, ROW_H)
        >
            <div
                class="p101-tree-row"
                style=format!("--p101-tree-level: {level}")
                title=title
                on:click=select
                on:mouseenter=move |_| state.hovered_span.set(Some(id))
            >
                <span class="p101-tree-toggle" aria-hidden="true" on:click=toggle>
                    {glyph}
                </span>
                <span class="p101-swatch" data-depth=derive::depth_attr(f.shown_depth)></span>
                <span class="p101-tree-name">
                    <bdi>{f.name.clone()}</bdi>
                </span>
                <span class="p101-tree-range">{range}</span>
                <span class="p101-tree-text" dir="auto">
                    {excerpt(cps, f.start, f.end)}
                </span>
            </div>
        </li>
    }
    .add_any_attr(crate::panels::aria_level(level as u64))
    .into_any()
}

/// A span's text for its tree row: as written, control characters shown
/// as escapes, the middle elided past 40 code points.
fn excerpt(cps: &[char], from: u64, to: u64) -> String {
    let len = cps.len();
    let from = usize::try_from(from).unwrap_or(len).min(len);
    let to = usize::try_from(to).unwrap_or(len).min(len).max(from);
    let s = &cps[from..to];
    let push = |out: &mut String, c: char| match c {
        '\n' => out.push_str("\\n"),
        '\t' => out.push_str("\\t"),
        '\r' => out.push_str("\\r"),
        c if c.is_control() => out.push_str(&format!("\\{}", c as u32)),
        c => out.push(c),
    };
    let mut out = String::new();
    if s.len() > 40 {
        s[..20].iter().for_each(|&c| push(&mut out, c));
        out.push('\u{2026}');
        s[s.len() - 19..].iter().for_each(|&c| push(&mut out, c));
    } else {
        s.iter().for_each(|&c| push(&mut out, c));
    }
    out
}
