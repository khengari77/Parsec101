//! Match information, a rail section (agent D): the facts of the selected
//! example, its span tree and its value, as in `ui/design/prototype.html`.
//! A tree row selects its span (`selected_span`) on click and hovers it
//! (`hovered_span`) under the pointer; the test string mirrors both.

use super::analysis::{Current, StaleDim, current};
use crate::derive::{self, FlatSpan, SpanPath};
use crate::layout::RailSection;
use crate::state::{AppState, RunPhase, RunResult, use_app_state};
use leptos::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use trace_contract::Status;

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
    let limit = state.options.with_untracked(|o| o.limit).unwrap_or(200);
    let value = e.value.clone().unwrap_or_default();
    let cut = ok && derive::value_is_cut(&value, limit);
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
                    {if ok { "ok" } else { "failed" }}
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
            span_tree(state, &flat, &c.cps).into_any()
        }}
        <h3 class="p101-subhead">"Value"</h3>
        {value_view}
    }
}

/// The shown spans as a tree; a hidden span's children move up to its parent.
fn span_tree(state: AppState, flat: &[FlatSpan], cps: &[char]) -> impl IntoView {
    let items: Vec<&FlatSpan> = flat.iter().filter(|f| f.shown).collect();
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); items.len()];
    let mut roots = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for (k, f) in items.iter().enumerate() {
        while let Some(&top) = stack.last() {
            if f.path.starts_with(&items[top].path) {
                break;
            }
            stack.pop();
        }
        match stack.last() {
            Some(&top) => kids[top].push(k),
            None => roots.push(k),
        }
        stack.push(k);
    }
    let collapsed = RwSignal::new(HashSet::<SpanPath>::new());
    let ctx = TreeCtx { state, items: &items, kids: &kids, cps, collapsed };
    let rows: Vec<AnyView> = roots.iter().map(|&r| ctx.item(r, 0)).collect();
    view! {
        <ul
            class="p101-tree"
            role="tree"
            aria-label="Span tree"
            on:mouseleave=move |_| state.hovered_span.set(None)
        >
            {rows}
        </ul>
    }
}

struct TreeCtx<'a> {
    state: AppState,
    items: &'a [&'a FlatSpan],
    kids: &'a [Vec<usize>],
    cps: &'a [char],
    collapsed: RwSignal<HashSet<SpanPath>>,
}

impl TreeCtx<'_> {
    fn item(&self, k: usize, level: usize) -> AnyView {
        let f = self.items[k];
        let state = self.state;
        let collapsed = self.collapsed;
        let has_kids = !self.kids[k].is_empty();
        let path = f.path.clone();
        let (p1, p2, p3, p4, p5) = (path.clone(), path.clone(), path.clone(), path.clone(), path.clone());
        let expanded = move || has_kids.then(|| (!collapsed.with(|c| c.contains(&p1))).to_string());
        let selected = move || state.selected_span.with(|s| s.as_ref() == Some(&p2)).to_string();
        let toggle = move |ev: leptos::ev::MouseEvent| {
            ev.stop_propagation();
            collapsed.update(|c| {
                if !c.remove(&p3) {
                    c.insert(p3.clone());
                }
            });
        };
        let glyph = move || {
            if !has_kids {
                ""
            } else if collapsed.with(|c| c.contains(&path)) {
                "\u{25b8}"
            } else {
                "\u{25be}"
            }
        };
        let select = move |_| {
            state.selected_span.update(|s| {
                *s = if s.as_ref() == Some(&p4) { None } else { Some(p4.clone()) };
            });
        };
        let children: Vec<AnyView> = self.kids[k].iter().map(|&c| self.item(c, level + 1)).collect();
        let range = derive::range_text(f.start, f.end);
        let title = format!("{} :: {range}", f.name);
        view! {
            <li role="treeitem" aria-expanded=expanded aria-selected=selected>
                <div
                    class="p101-tree-row"
                    style=format!("--p101-tree-level: {level}")
                    title=title
                    on:click=select
                    on:mouseenter=move |_| state.hovered_span.set(Some(p5.clone()))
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
                        {excerpt(self.cps, f.start, f.end)}
                    </span>
                </div>
                {has_kids.then(|| view! { <ul role="group">{children}</ul> })}
            </li>
        }
        .into_any()
    }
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
