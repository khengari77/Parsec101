//! The status bar, and the raw answer for debugging. Owned by agent
//! C; the bootstrap's version.

use crate::layout::RailSection;
use crate::runtime::RawAnswer;
use crate::state::{RunPhase, RunResult, use_app_state};
use leptos::prelude::*;

fn describe(phase: &RunPhase) -> String {
    match phase {
        RunPhase::Idle => "idle".into(),
        RunPhase::Booting { .. } => "booting the runtime".into(),
        RunPhase::Compiling => "compiling".into(),
        RunPhase::Running => "running".into(),
        RunPhase::Done(RunResult::Trace(doc)) => {
            let ok = doc.examples.iter().filter(|e| e.status == trace_contract::Status::Ok).count();
            format!("{ok} of {} examples parse", doc.examples.len())
        }
        RunPhase::Done(RunResult::Compile(d)) => format!("{} compile errors", d.len()),
        RunPhase::Done(RunResult::Rejected(_)) => "refused".into(),
        RunPhase::Done(RunResult::Runtime(m)) => format!("the parser threw: {m}"),
        RunPhase::Done(RunResult::TimedOut) => "timed out".into(),
        RunPhase::Done(RunResult::Crashed(m)) => format!("the worker crashed: {m}"),
        RunPhase::Done(RunResult::Broken(m)) => format!("broken: {m}"),
    }
}

/// `data-status` for the bar: ok, fail, warn or running.
fn status_of(phase: &RunPhase) -> &'static str {
    match phase {
        RunPhase::Idle => "ok",
        RunPhase::Booting { .. } | RunPhase::Compiling | RunPhase::Running => "running",
        RunPhase::Done(RunResult::Trace(doc)) if doc.examples.iter().any(|e| e.truncated) => "warn",
        RunPhase::Done(RunResult::Trace(_)) => "ok",
        RunPhase::Done(RunResult::TimedOut) => "warn",
        RunPhase::Done(_) => "fail",
    }
}

/// The status bar at the foot of the page.
#[component]
pub fn StatusPanel() -> impl IntoView {
    let state = use_app_state();
    view! {
        <footer
            class="p101-statusbar"
            data-panel="status"
            data-status=move || state.run.with(|r| status_of(&r.phase))
            role="status"
        >
            <span class="p101-statusbar-state">
                <span class="p101-dot"></span>
                <span data-testid="run-status">{move || state.run.with(|r| describe(&r.phase))}</span>
            </span>
            <span class="p101-statusbar-end">
                <span>{move || state.options.with(|o| o.cap.map(|c| format!("cap {c}")))}</span>
                <span>"MicroHs · wasm worker"</span>
            </span>
        </footer>
    }
}

/// The worker's last answer as JSON, folded, for debugging.
#[component]
pub fn RawAnswerPanel() -> impl IntoView {
    let raw = use_context::<RawAnswer>();
    view! {
        <RailSection title="Raw answer" panel="raw-answer" collapsed=true>
            <pre class="p101-value" data-testid="raw-answer">
                {move || raw.and_then(|r| r.0.get()).unwrap_or_default()}
            </pre>
        </RailSection>
    }
}
