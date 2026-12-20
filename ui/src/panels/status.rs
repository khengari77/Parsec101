//! The runtime's status, and the raw answer for debugging. Owned by agent
//! C; the bootstrap's version.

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

/// One line of status and the raw answer.
#[component]
pub fn StatusPanel() -> impl IntoView {
    let state = use_app_state();
    let raw = use_context::<RawAnswer>();
    view! {
        <div class="p101-status" data-panel="status">
            <span class="p101-badge" data-testid="run-status">
                {move || state.run.with(|r| describe(&r.phase))}
            </span>
            <details>
                <summary>"Raw answer"</summary>
                <pre data-testid="raw-answer">{move || raw.and_then(|r| r.0.get()).unwrap_or_default()}</pre>
            </details>
        </div>
    }
}
