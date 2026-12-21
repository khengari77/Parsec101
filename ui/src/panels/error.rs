//! Error, a rail section (agent D): where the selected example failed, what
//! parsec expected there, the labels that had consumed input, the
//! alternatives tried at the offset with whether each made it into parsec's
//! message, and the rewinds and commits that changed course (rules F5 to F7).
//! The structure follows `ui/design/prototype.html` and the Phase 4 error
//! view; the position is always `error.offset`.

use super::analysis::{
    Current, StaleDim, current, fail_count, hover, open_node, open_step, parts_view, sentences, tag_view,
};
use super::match_info::no_trace;
use crate::derive::{self, AltOutcome, Alternative, NodeKind, Outcome, Reason, Sentence};
use crate::layout::RailSection;
use crate::state::{AppState, use_app_state};
use leptos::prelude::*;
use std::sync::Arc;

/// Error.
#[component]
pub fn ErrorPanel() -> impl IntoView {
    let state = use_app_state();
    let cur = current(state);
    let said = sentences(state, cur);
    let failed = fail_count(state);
    let meta = Signal::derive(move || match failed.get() {
        Some((0, _)) => "none".to_string(),
        Some((k, n)) => format!("{k} of {n} failed"),
        None => String::new(),
    });
    view! {
        <RailSection title="Error" panel="error" meta=meta>
            <StaleDim>
            {move || match cur.get() {
                Some(c) => body(state, c, said).into_any(),
                None => no_trace(state).into_any(),
            }}
            </StaleDim>
        </RailSection>
    }
}

fn body(state: AppState, c: Arc<Current>, said: Memo<Vec<Sentence>>) -> AnyView {
    let e = &c.example;
    if let Some(text) = e.exception.clone() {
        return view! {
            <p class="p101-empty">
                <strong>"Exception. "</strong>
                "The parser threw on this test string; the other strings ran as usual."
            </p>
            <pre class="p101-value" dir="auto">{text}</pre>
            {e.attempts.is_empty().then(|| view! {
                <p class="p101-hint">"It threw during the parse, so its trace is lost too."</p>
            })}
        }
        .into_any();
    }
    let Some(er) = e.error.clone() else {
        let len = c.cps.len() as u64;
        let consumed = e.consumed;
        return view! {
            <p class="p101-empty">
                <strong>"No error. "</strong>
                "The parser succeeded on this test string."
            </p>
            {(consumed < len).then(|| view! {
                <p class="p101-hint">
                    {format!("It stopped at {consumed} and left the rest unread; end the parser with ")}
                    <code>"<* eof"</code>
                    " if the whole input should match."
                </p>
            })}
        }
        .into_any();
    };
    let off = er.offset;
    let error_step = c.error_step;
    let chips = |xs: &[String], status: Option<&'static str>| -> AnyView {
        if xs.is_empty() {
            return view! { <span class="p101-hint">"none"</span> }.into_any();
        }
        xs.iter()
            .map(|x| {
                let u = derive::unshow(x);
                let title = (u != *x).then(|| format!("parsec wrote {x}"));
                view! {
                    <span class="p101-badge" data-status=status dir="auto" title=title>
                        {u}
                    </span>
                }
            })
            .collect_view()
            .into_any()
    };
    let c2 = Arc::clone(&c);
    let c3 = Arc::clone(&c);
    let row = "display: flex; flex-wrap: wrap; align-items: center; gap: var(--p101-space-2)";
    view! {
        <div class="p101-banner" data-status="fail">
            <p class="p101-banner-title">
                <span class="p101-dot"></span>
                {format!("#{} \u{b7} line {}, column {} \u{b7} offset {off}", c.index + 1, er.line, er.column)}
            </p>
            {caret_line(&c.cps, off, er.line)}
            <pre dir="auto">{er.rendered.clone()}</pre>
            <div style=format!("{row}; margin-top: var(--p101-space-3)")>
                <span class="p101-label">"expected"</span>
                {chips(&er.expected, None)}
                <span class="p101-label">"got"</span>
                {chips(&er.unexpected, Some("fail"))}
            </div>
            {(!er.messages.is_empty()).then(|| view! {
                <div style=format!("{row}; margin-top: var(--p101-space-2)")>
                    <span class="p101-label">"messages"</span>
                    {chips(&er.messages, None)}
                </div>
            })}
            <div style="margin-top: var(--p101-space-3)">
                <button
                    class="p101-btn p101-btn--sm"
                    type="button"
                    disabled=error_step.is_none()
                    on:click=move |_| open_step(state, &c3, error_step)
                >
                    "Show in the debugger"
                </button>
            </div>
        </div>
        {chain_view(state, &c, off)}
        {alternatives_view(state, &c, off)}
        {move || why_view(state, &c2, &said.get())}
    }
    .into_any()
}

/// The line holding the error, the caret before the character at the
/// offset and a wavy line under the rest of the line.
fn caret_line(cps: &[char], off: u64, line: u64) -> AnyView {
    let len = cps.len();
    let o = usize::try_from(off).unwrap_or(len).min(len);
    let start = cps[..o].iter().rposition(|&c| c == '\n').map_or(0, |p| p + 1);
    let end = cps[o..].iter().position(|&c| c == '\n').map_or(len, |p| o + p);
    let before: String = cps[start..o].iter().collect();
    let rest: String = cps[o..end].iter().collect();
    let past = if o >= len {
        Some("end of input")
    } else if o >= end {
        Some("end of line")
    } else {
        None
    };
    view! {
        <div
            class="p101-teststring"
            style="background: transparent; margin-bottom: var(--p101-space-3)"
            aria-label=format!("line {line} with the error position marked")
        >
            <div
                class="p101-teststring-layer"
                dir="auto"
                style="padding: 0; font-size: var(--p101-text-md)"
            >
                {before}
                <span
                    class="p101-error-at"
                    aria-label="parse error here"
                    title=format!("offset {off}")
                    style="--p101-span-border: var(--p101-error-mark)"
                ></span>
                <span class="p101-error-rest">{rest}</span>
                {past.map(|p| view! { " " <span class="p101-hint">{p}</span> })}
            </div>
        </div>
    }
    .into_any()
}

/// "Where it failed": the labels that had consumed input at the error.
fn chain_view(state: AppState, c: &Arc<Current>, off: u64) -> AnyView {
    let chain = derive::failure_chain(&c.example, &c.tree);
    let hint = match chain.len() {
        0 => {
            "No label had consumed input when the error happened: every alternative failed empty at this offset."
        }
        1 => "This label had consumed input when the error happened, so it could not step back.",
        _ => {
            "Each of these labels had consumed input when the error happened, so none of them could step back."
        }
    };
    let links: Vec<AnyView> = chain
        .iter()
        .enumerate()
        .map(|(j, &id)| {
            let n = c.tree.node(id);
            let at = n.at;
            let c2 = Arc::clone(c);
            view! {
                {(j > 0).then(|| view! { <span class="p101-crumb-sep" aria-hidden="true">"\u{203a}"</span> })}
                <button
                    class="p101-btn p101-btn--ghost p101-btn--sm"
                    type="button"
                    title="Open its close in the debugger"
                    on:click=move |_| open_node(state, &c2, id, true)
                    on:mouseenter=move |_| hover(state, Some((at, off)), Some(id))
                    on:mouseleave=move |_| hover(state, None, None)
                >
                    <bdi>{n.label.clone()}</bdi>
                    <span class="p101-tree-range">{format!(" {at}\u{2013}{off}")}</span>
                </button>
            }
            .into_any()
        })
        .collect();
    view! {
        <h3 class="p101-subhead">"Where it failed"</h3>
        {(!links.is_empty()).then(|| view! {
            <nav class="p101-crumbs" aria-label="Labels that had consumed input" style="flex-wrap: wrap">
                {links}
            </nav>
        })}
        <p class="p101-hint">{hint}</p>
    }
    .into_any()
}

/// "Tried at offset N": each alternative, how it ended, and whether it is
/// in parsec's message.
fn alternatives_view(state: AppState, c: &Arc<Current>, off: u64) -> AnyView {
    let alts = derive::alternatives_at(&c.example, &c.tree, off);
    let body = if alts.count == 0 {
        let text = if c.example.truncated {
            "The trace stops before the parse got here (it hit its cap). Raise the cap to see what was tried."
        } else {
            "No labelled parser started here. Add <?> labels to see the alternatives."
        };
        view! { <p class="p101-hint">{text}</p> }.into_any()
    } else {
        let mut items: Vec<AnyView> = Vec::new();
        for g in &alts.groups {
            let p = c.tree.node(g.parent);
            let head = if p.kind == NodeKind::Root {
                view! { "at the top level" }.into_any()
            } else {
                let words = match p.outcome {
                    Some(Outcome::Ok) => "succeeded",
                    Some(Outcome::FailEmpty) => "failed without consuming",
                    Some(Outcome::FailConsumed) => "failed after consuming input",
                    Some(Outcome::Open) | None => "still open",
                };
                view! {
                    "inside "
                    <strong><bdi>{p.label.clone()}</bdi></strong>
                    {format!(" (started at {}, {words})", p.at)}
                }
                .into_any()
            };
            items.push(
                view! { <li class="p101-label" style="padding-top: var(--p101-space-2)">{head}</li> }
                    .into_any(),
            );
            for a in &g.alts {
                items.push(alt_row(state, c, a));
            }
        }
        view! {
            <ul class="p101-list" aria-label=format!("Alternatives tried at offset {off}")>
                {items}
            </ul>
        }
        .into_any()
    };
    view! {
        <h3 class="p101-subhead">{format!("Tried at offset {off}")}</h3>
        {body}
    }
    .into_any()
}

fn alt_row(state: AppState, c: &Arc<Current>, a: &Alternative) -> AnyView {
    let depth = a.depth;
    let n = c.tree.node(a.node);
    let (from, to) = n.range();
    let id = a.node;
    let label_of = |x: Option<usize>| x.map(|x| c.tree.node(x).label.clone()).unwrap_or_default();
    let verdict: AnyView = match a.reason {
        Reason::Reported => "yes".into_any(),
        Reason::Via => view! {
            "yes, as " <bdi>{label_of(a.via)}</bdi>
            " inside it (a failure after consuming keeps the inner expectation)"
        }
        .into_any(),
        Reason::LoopEnd => "no: it only ended a loop or option inside a parser that succeeded".into_any(),
        Reason::Replaced => {
            view! { "no: replaced by the label " <bdi>{label_of(a.by)}</bdi> " around it" }.into_any()
        }
        Reason::Superseded => {
            "no: a later parser failed after consuming input here, and parsec keeps only that error"
                .into_any()
        }
        Reason::Dropped => "no: parsec merged it away".into_any(),
    };
    let (status, glyph, word) = match a.outcome {
        AltOutcome::OkEmpty => (Some("ok"), "\u{2713}", "ok (nothing)"),
        AltOutcome::FailEmpty => (Some("fail"), "\u{2717}", "fail-empty"),
        AltOutcome::FailConsumed => (Some("fail"), "\u{2717}", "fail-consumed"),
    };
    let in_message = a.reason.in_message();
    let c2 = Arc::clone(c);
    let style = format!(
        "display: block; padding-inline-start: calc({depth} * var(--p101-space-5) + var(--p101-space-3)){}",
        if in_message { "" } else { "; opacity: 0.7" }
    );
    view! {
        <li>
            <button
                class="p101-list-item"
                type="button"
                style=style
                title="Open it in the debugger"
                on:click=move |_| open_node(state, &c2, id, true)
                on:mouseenter=move |_| hover(state, Some((from, to)), Some(id))
                on:mouseleave=move |_| hover(state, None, None)
            >
                <span style="display: flex; flex-wrap: wrap; align-items: center; gap: var(--p101-space-2)">
                    <bdi>{a.label.clone()}</bdi>
                    {tag_view(status, glyph, word)}
                </span>
                <span class="p101-hint" style="display: block">
                    <span class="p101-sr-only">"In parsec's message? "</span>
                    {verdict}
                </span>
            </button>
        </li>
    }
    .into_any()
}

/// "Why other alternatives did or did not run": the F5 and F6 sentences,
/// each F7 as a fix under the one before it.
fn why_view(state: AppState, c: &Arc<Current>, said: &[Sentence]) -> AnyView {
    let mut boxes: Vec<(Sentence, Vec<Sentence>)> = Vec::new();
    for s in said.iter().filter(|s| matches!(s.rule, "F5" | "F6" | "F7")) {
        if s.rule == "F7" {
            if let Some(b) = boxes.last_mut() {
                b.1.push(s.clone());
            }
        } else {
            boxes.push((s.clone(), Vec::new()));
        }
    }
    let views: Vec<AnyView> = boxes
        .into_iter()
        .map(|(s, fixes)| {
            let rewind = s.rule == "F5";
            let (status, glyph, word) =
                if rewind { ("running", "\u{21ba}", "rewind") } else { ("warn", "\u{2691}", "commit") };
            let (from, to, node) = (s.from, s.to, s.node);
            let c2 = Arc::clone(c);
            view! {
                <div
                    class="p101-banner"
                    data-status=status
                    style="margin-top: var(--p101-space-2); font-size: var(--p101-text-sm)"
                    on:mouseenter=move |_| hover(state, Some((from, to)), node)
                    on:mouseleave=move |_| hover(state, None, None)
                >
                    <p style="margin: 0">
                        {tag_view(Some(status), glyph, word)}
                        " "
                        {parts_view(&s.parts)}
                    </p>
                    {fixes
                        .iter()
                        .map(|f| view! { <p class="p101-hint" style="margin: var(--p101-space-2) 0 0">"Fix? " {parts_view(&f.parts)}</p> })
                        .collect_view()}
                    {node.map(|id| view! {
                        <button
                            class="p101-btn p101-btn--ghost p101-btn--sm"
                            type="button"
                            style="margin-top: var(--p101-space-2)"
                            on:click=move |_| open_node(state, &c2, id, false)
                        >
                            "Show this step"
                        </button>
                    })}
                </div>
            }
            .into_any()
        })
        .collect();
    view! {
        <h3 class="p101-subhead">"Why other alternatives did or did not run"</h3>
        {if views.is_empty() {
            view! { <p class="p101-hint">"No try or choice changed course at this offset."</p> }.into_any()
        } else {
            views.into_any()
        }}
    }
    .into_any()
}
