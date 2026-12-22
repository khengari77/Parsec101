//! The status bar, and the raw answer for debugging. Owned by agent C.
//!
//! One line, as in the prototype: the state, what the run found, the
//! selected test string's counts, the time (the worker's own timings when
//! it answered, `runtime::done`), then the cap. A Cancel button
//! shows while a run is in flight.

use crate::layout::RailSection;
use crate::raw::Raw;
use crate::runtime::{RawAnswer, RunClock, RunControl};
use crate::shell;
use crate::state::{AppState, RunPhase, RunResult, RunState, use_app_state};
use leptos::prelude::*;
use trace_contract::{Example, Status, TraceDoc};
use worker_client::protocol::Diagnostic;

/// The engine's event cap when the options leave it out.
const DEFAULT_CAP: u64 = 2000;

/// What the bar says.
struct Line {
    /// `data-status`: ok, fail, warn or running.
    status: &'static str,
    /// The bold word by the dot.
    word: String,
    /// The main text (`data-testid="run-status"`).
    text: String,
    /// The selected test string's counts, after a trace.
    detail: Option<String>,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The first line of a compiler message, which can run over several.
fn first_line(message: &str) -> &str {
    message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

/// A compiler message on one line. MicroHs says only `syntax` for a parse
/// error, with the token it found on the next line.
fn summary(message: &str) -> String {
    let head = first_line(message);
    if head != "syntax" {
        return head.to_owned();
    }
    let found = message.lines().find_map(|l| l.trim().strip_prefix("found:")).map(str::trim);
    match found {
        Some(";") => "syntax error at the end of a line or block".into(),
        Some(f) if !f.is_empty() => format!("syntax error at {f}"),
        _ => "syntax error".into(),
    }
}

/// An exception's first line, without MicroHs's `error: "file",line:col: `
/// prefix (a place in a library, not in the user's module).
fn exception_summary(message: &str) -> &str {
    let line = first_line(message);
    let rest = line.strip_prefix("error: ").unwrap_or(line);
    if rest.starts_with('"')
        && let Some(end) = rest[1..].find('"')
        && let Some(colon) = rest[end + 2..].find(": ")
    {
        let place = &rest[end + 2..end + 2 + colon];
        if place.starts_with(',') && place[1..].chars().all(|c| c.is_ascii_digit() || c == ':') {
            return &rest[end + 2 + colon + 2..];
        }
    }
    rest
}

fn at(d: &Diagnostic) -> String {
    match (d.line, d.column) {
        (Some(l), Some(c)) => format!("line {l}, column {c}"),
        (Some(l), None) => format!("line {l}"),
        _ => String::new(),
    }
}

fn diagnostics_text(ds: &[Diagnostic], what: &str) -> String {
    let Some(first) = ds.iter().find(|d| d.line.is_some()).or(ds.first()) else {
        return format!("{what}, with no message");
    };
    let place = at(first);
    let place = if place.is_empty() { String::new() } else { format!(", {place}") };
    format!("{}{place}: {}", plural(ds.len(), what, &format!("{what}s")), summary(&first.message))
}

fn example_detail(i: usize, e: &Example) -> String {
    let len = e.input.chars().count();
    let attempts = plural(e.attempts.len(), "attempt", "attempts");
    match (&e.status, &e.error) {
        (Status::Exception, _) => {
            format!("#{} · threw: {} · {attempts}", i + 1, summary(e.exception.as_deref().unwrap_or("")))
        }
        (Status::Fail, Some(err)) => format!(
            "#{} · line {}, column {} · consumed {}/{len} · {attempts}",
            i + 1,
            err.line,
            err.column,
            e.consumed
        ),
        _ => format!(
            "#{} · {} · {attempts} · consumed {}/{len}",
            i + 1,
            plural(e.spans.len(), "span", "spans"),
            e.consumed
        ),
    }
}

fn trace_line(state: AppState, doc: &TraceDoc) -> Line {
    let total = doc.examples.len();
    let ok = doc.examples.iter().filter(|e| e.status == Status::Ok).count();
    let threw = doc.examples.iter().filter(|e| e.status == Status::Exception).count();
    let text = if threw == 0 {
        format!("{ok} of {total} examples parse")
    } else {
        format!("{ok} of {total} examples parse · {threw} threw")
    };
    let selected = state.selected_example.get();
    let index = state.examples.with(|ex| ex.iter().position(|e| e.id == selected)).unwrap_or(0);
    let example = state.trace_run.with(|run| {
        state.examples.with(|ex| {
            let e = ex.get(index)?;
            shell::entry_index(&doc.examples, &run.ids, e.id, &e.text, false)
        })
    });
    let example = example.map(|at| &doc.examples[at]);
    if let Some(t) = doc.examples.iter().position(|e| e.truncated) {
        let cap = state.trace_run.with(|r| r.cap).unwrap_or(DEFAULT_CAP);
        return Line {
            status: "warn",
            word: "truncated".into(),
            text,
            detail: Some(format!("#{}: event cap {cap} reached · spans may be incomplete", t + 1)),
        };
    }
    let status = example.map(|e| e.status);
    let fails = status.is_some_and(|s| s != Status::Ok);
    Line {
        status: if fails { "fail" } else { "ok" },
        word: if status == Some(Status::Exception) {
            "threw"
        } else if fails {
            "fail"
        } else {
            "ok"
        }
        .into(),
        text,
        detail: example.map(|e| example_detail(index, e)),
    }
}

fn line(state: AppState, run: &RunState) -> Line {
    let l = |status, word: &str, text: String| Line { status, word: word.into(), text, detail: None };
    match &run.phase {
        RunPhase::Idle => l("ok", "ready", "edit the grammar or a test string to run".into()),
        RunPhase::Booting { progress } => l(
            "running",
            "starting",
            match progress {
                Some(p) => format!("starting the Haskell runtime… {p}%"),
                None => "starting the Haskell runtime…".into(),
            },
        ),
        RunPhase::Compiling => l("running", "running", "compiling UserParser.hs…".into()),
        RunPhase::Running => {
            let n = state.examples.with(Vec::len);
            l("running", "running", format!("running {}…", plural(n, "test string", "test strings")))
        }
        RunPhase::Done(RunResult::Trace(doc)) => trace_line(state, doc),
        RunPhase::Done(RunResult::Compile(ds)) => {
            l("fail", "compile error", format!("UserParser.hs: {}", diagnostics_text(ds, "error")))
        }
        RunPhase::Done(RunResult::Rejected(ds)) => {
            l("fail", "not allowed", format!("the playground refused the module: {}", diagnostics_text(ds, "problem")))
        }
        RunPhase::Done(RunResult::Runtime(m)) => {
            l("fail", "runtime error", format!("the parser threw an exception: {}", exception_summary(m)))
        }
        RunPhase::Done(RunResult::Internal(m)) => l(
            "fail",
            "internal error",
            format!("Parsec101 failed, not your parser: {m}; please report it, with the share link"),
        ),
        RunPhase::Done(RunResult::TimedOut) => l(
            "warn",
            "timed out",
            "the run took too long and was stopped; the parser may loop forever (left recursion, or a definition that only refers to itself)"
                .into(),
        ),
        RunPhase::Done(RunResult::Crashed(m)) => {
            l("fail", "crashed", format!("the runtime crashed: {m}; a fresh one starts for the next run"))
        }
        RunPhase::Done(RunResult::Broken(m)) => {
            l("fail", "broken", format!("the Haskell runtime can't start: {m}; reload the page to try again"))
        }
        RunPhase::Done(RunResult::Cancelled) => {
            l("warn", "cancelled", "run cancelled; edit, or press Ctrl+Enter to run again".into())
        }
    }
}

/// The whole of an error message, for the tooltip.
fn full_message(state: AppState) -> Option<String> {
    state.run.with(|r| match &r.phase {
        RunPhase::Done(RunResult::Compile(ds) | RunResult::Rejected(ds)) => Some(
            ds.iter()
                .map(|d| {
                    let place = at(d);
                    if place.is_empty() { d.message.clone() } else { format!("{place}: {}", d.message) }
                })
                .collect::<Vec<_>>()
                .join("\n\n"),
        ),
        RunPhase::Done(
            RunResult::Runtime(m) | RunResult::Internal(m) | RunResult::Crashed(m) | RunResult::Broken(m),
        ) => Some(m.clone()),
        _ => None,
    })
}

fn seconds(ms: f64) -> String {
    format!("{:.1} s", ms / 1000.0)
}

/// The finished run's time, split into compile and run when it compiled.
fn timing(run: &RunState) -> Option<String> {
    let get = |k: &str| run.timings.get(k).and_then(serde_json::Value::as_f64);
    let total = get("total")?;
    Some(match get("compile") {
        Some(c) => format!(
            "{} · compile {} + run {}",
            seconds(total),
            seconds(c),
            seconds(get("run").unwrap_or(0.0))
        ),
        None => seconds(total),
    })
}

fn in_flight(phase: &RunPhase) -> bool {
    matches!(phase, RunPhase::Booting { .. } | RunPhase::Compiling | RunPhase::Running)
}

/// The status bar at the foot of the page.
#[component]
pub fn StatusPanel() -> impl IntoView {
    let state = use_app_state();
    let clock = use_context::<RunClock>();
    let control = use_context::<RunControl>();
    let notice = use_context::<crate::runtime::RuntimeNotice>();
    let line = Memo::new(move |_| {
        state.run.with(|r| {
            let l = line(state, r);
            (l.status, l.word, l.text, l.detail)
        })
    });
    let running = Memo::new(move |_| state.run.with(|r| in_flight(&r.phase)));
    let time = move || {
        if running.get() { clock.and_then(|c| c.elapsed.get()).map(seconds) } else { state.run.with(timing) }
    };
    // From the trace on screen, so they stay (dimmed with it) during a run.
    let ok_fail = move || {
        state.last_trace.with(|doc| {
            doc.as_ref().map(|doc| {
                let ok = doc.examples.iter().filter(|e| e.status == Status::Ok).count();
                (ok, doc.examples.len() - ok)
            })
        })
    };
    // The hint is about the results; an error line says enough by itself.
    let stale_results = move || {
        state.stale.get() && state.run.with(|r| matches!(r.phase, RunPhase::Done(RunResult::Trace(_))))
    };
    view! {
        <footer
            class="p101-statusbar"
            data-panel="status"
            data-status=move || line.with(|l| l.0)
            data-stale=move || state.stale.get().then_some("")
            role="status"
        >
            <span class="p101-statusbar-state" data-testid="run-word">
                <span class="p101-dot" data-status=move || line.with(|l| l.0)></span>
                {move || line.with(|l| l.1.clone())}
            </span>
            <span data-testid="run-status" title=move || full_message(state)>
                {move || line.with(|l| l.2.clone())}
            </span>
            {move || {
                line.with(|l| l.3.clone())
                    .map(|d| {
                        view! {
                            <span class="p101-statusbar-sep">"·"</span>
                            <span data-testid="run-detail">{d}</span>
                        }
                    })
            }}
            {move || {
                time()
                    .map(|t| {
                        view! {
                            <span class="p101-statusbar-sep">"·"</span>
                            <span data-testid="run-time">{t}</span>
                        }
                    })
            }}
            <Show when=stale_results>
                <span class="p101-statusbar-sep">"·"</span>
                <span title="The editors changed since this result; it reruns when you pause">"out of date"</span>
            </Show>
            // The runtime in use still works; a new one can't start from this
            // page's files any more.
            {move || {
                notice
                    .and_then(|n| n.0.get())
                    .map(|reason| {
                        let title = format!(
                            "{}. Runs go on in the runtime already started; reload the page before it is replaced. ({reason})",
                            crate::runtime::UPDATED
                        );
                        view! {
                            <span class="p101-statusbar-sep">"·"</span>
                            <span class="p101-badge" data-status="warn" data-testid="runtime-notice" title=title>
                                "site updated: reload the page"
                            </span>
                        }
                    })
            }}
            {move || {
                (running.get() && control.is_some())
                    .then(|| {
                        view! {
                            <button
                                class="p101-btn p101-btn--ghost p101-btn--sm"
                                data-testid="run-cancel"
                                on:click=move |_| {
                                    if let Some(c) = control {
                                        c.cancel.notify();
                                    }
                                }
                            >
                                "Cancel"
                            </button>
                        }
                    })
            }}
            <span class="p101-statusbar-end">
                {move || {
                    ok_fail()
                        .map(|(ok, fail)| {
                            view! {
                                <span>
                                    <span class="p101-badge" data-status="ok">{format!("{ok} ok")}</span>
                                    " "
                                    <span class="p101-badge" data-status=(fail > 0).then_some("fail")>
                                        {format!("{fail} fail")}
                                    </span>
                                </span>
                            }
                        })
                }}
                <span>{move || format!("cap {}", state.options.with(|o| o.cap).unwrap_or(DEFAULT_CAP))}</span>
                <span>"MicroHs · wasm worker"</span>
                // A file next to index.html (ui/scripts/stage-build.sh), so a
                // relative link works under any sub-path.
                <a
                    href="THIRD_PARTY_NOTICES.txt"
                    target="_blank"
                    rel="noopener"
                    data-testid="licences"
                    title="Third-party components and their licences"
                >
                    "Licences"
                </a>
            </span>
        </footer>
    }
}

/// The worker's last answer as JSON, folded, for debugging. Formatted only
/// while open, and a run's trace, a string of megabytes, is let go when it
/// closes (`raw.rs`).
#[component]
pub fn RawAnswerPanel() -> impl IntoView {
    let raw = use_context::<RawAnswer>().unwrap_or_default();
    let open = raw.open;
    Effect::new(move || {
        if !open.get() {
            raw.answer.update(|a| a.iter_mut().for_each(Raw::drop_trace));
        }
    });
    let text = move || {
        if !open.get() {
            return String::new();
        }
        raw.answer.with(|a| a.as_ref().map(Raw::text)).unwrap_or_default()
    };
    view! {
        <RailSection title="Raw answer" panel="raw-answer" open=open>
            <pre class="p101-value" data-testid="raw-answer">{text}</pre>
        </RailSection>
    }
}
