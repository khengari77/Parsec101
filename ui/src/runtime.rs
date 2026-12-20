//! Runs the parser: wraps `worker_client::web::Client` and is the only
//! writer of `run` and `last_trace` (ui/CONTRACT.md, "Data flow"). Owned by
//! agent C.
//!
//! The bootstrap's version: one client, a fixed 300 ms debounce instead of
//! `edit-timing`'s waits, and the raw answer kept for the status panel.

use crate::state::{AppState, Options, RunPhase, RunResult, RunState};
use leptos::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use trace_contract::TraceDoc;
use worker_client::protocol::{Engine, Outcome, RunOptions};
use worker_client::supervisor::{Answer, Config, Request, Status};
use worker_client::web::Client;

/// The last answer, as pretty JSON, for debugging (status panel).
#[derive(Clone, Copy)]
pub struct RawAnswer(pub RwSignal<Option<String>>);

/// `path` resolved against the page's URL.
fn url(path: &str) -> String {
    let base = web_sys::window().and_then(|w| w.location().href().ok()).unwrap_or_default();
    web_sys::Url::new_with_base(path, &base).map(|u| u.href()).unwrap_or_else(|_| path.to_owned())
}

/// How long a run, compile included, may take.
const RUN_TIMEOUT_MS: u64 = 30_000;

/// The engine the site serves: `build/` holds the MicroHs web build and the
/// harness (as `.txt`, a type every static host serves).
fn engine() -> Engine {
    Engine {
        id: "parsec-traced".into(),
        build_url: url("build/"),
        harness_url: url("build/Harness.hs.txt"),
        harness_version: 1,
    }
}

fn run_options(o: &Options) -> RunOptions {
    RunOptions { limit: o.limit, cap: o.cap, tokens: o.tokens.then_some(true), ..RunOptions::default() }
}

/// Boots the worker and runs the parser whenever the source, the examples
/// or the options change. Call once, inside `App`.
pub fn start(state: AppState) {
    let raw = RawAnswer(RwSignal::new(None));
    provide_context(raw);
    // The default heap (32M cells, about 448 MiB of wasm memory). The run
    // timeout counts the compile too, and the default 5 s is short for a
    // first compile on a busy machine; the integrator should settle this.
    let mut config = Config::new(engine());
    config.run_timeout = RUN_TIMEOUT_MS;
    let client = Client::new(&url("worker/worker.js"), config);
    let generation = Rc::new(Cell::new(0u64));
    Effect::new(move |_| {
        let req = Request {
            source: state.source.get(),
            examples: state.examples.with(|ex| ex.iter().map(|e| e.text.clone()).collect()),
            options: state.options.with(run_options),
        };
        let g = generation.get() + 1;
        generation.set(g);
        let generation = generation.clone();
        let client = client.clone();
        set_timeout(
            move || {
                if generation.get() == g {
                    run(&client, state, raw, req);
                }
            },
            Duration::from_millis(300),
        );
    });
}

fn run(client: &Client, state: AppState, raw: RawAnswer, req: Request) {
    let phase = if client.status() == Status::Booting {
        RunPhase::Booting { progress: None }
    } else {
        RunPhase::Compiling
    };
    state.run.set(RunState { phase, ..RunState::default() });
    let id = client.run(
        req,
        Box::new(move |ok| {
            if ok {
                state.run.update(|r| r.phase = RunPhase::Running);
            }
        }),
        Box::new(move |answer| {
            raw.0.set(serde_json::to_string_pretty(&answer).ok());
            let result = match answer {
                Answer::Done { outcome: Outcome::Run { json } } => {
                    match serde_json::from_str::<TraceDoc>(&json) {
                        Ok(doc) => {
                            state.last_trace.set(Some(doc.clone()));
                            RunResult::Trace(doc)
                        }
                        Err(e) => RunResult::Runtime(format!("the trace didn't decode: {e}")),
                    }
                }
                Answer::Done { outcome: Outcome::Compile { diagnostics, .. } } => {
                    RunResult::Compile(diagnostics)
                }
                Answer::Done { outcome: Outcome::RuntimeError { message, .. } } => {
                    RunResult::Runtime(message)
                }
                Answer::Done { outcome: Outcome::Rejected { diagnostics } } => {
                    RunResult::Rejected(diagnostics)
                }
                // A newer run replaced this one; its answer follows.
                Answer::Done { outcome: Outcome::Cancelled } | Answer::Cancelled | Answer::Superseded => {
                    return;
                }
                Answer::TimedOut => RunResult::TimedOut,
                Answer::Crashed { kind, reason } => RunResult::Crashed(format!("{kind:?}: {reason}")),
                Answer::Broken { reason } => RunResult::Broken(reason),
            };
            state.run.update(|r| r.phase = RunPhase::Done(result));
        }),
    );
    state.run.update(|r| r.id = Some(id));
}
