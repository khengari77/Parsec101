//! Fixture mode: `?fixture=<name>` loads `parsec-traced/golden/<name>.json`
//! into `last_trace`, with that grammar's source and examples, and never
//! boots the worker (ui/CONTRACT.md, "Fixtures"). Owned by the bootstrap.
//!
//! Trunk copies the files into the site (ui/index.html):
//!
//! - `fixtures/golden/<name>.json`, the traces;
//! - `fixtures/grammars/<name>/`, the grammars (spike/grammars and
//!   parsec-traced/golden/grammars together).
//!
//! A grammar's folder has `UserParser.hs.txt`, `examples.json` and
//! `options.json`, `{"cap": N|null, "tokens": bool}`: the options the golden
//! file was made with, always present so no fetch ends in a 404. (`.txt`: a
//! static host serves only known types.)

use crate::state::{AppState, RunPhase, RunResult, RunState, TraceRun};
use leptos::prelude::*;
use trace_contract::TraceDoc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

/// The fixtures there are.
pub const NAMES: [&str; 8] = ["json", "date", "expr", "ints", "choice", "capped", "unicode", "throws"];

/// The value of a query parameter of the page's URL.
#[must_use]
pub fn query_param(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search).ok()?.get(name)
}

/// The text at `url`, relative to the page, or `None` if it isn't there.
pub async fn fetch_text(url: &str) -> Option<String> {
    let window = web_sys::window()?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str(url)).await.ok()?.dyn_into().ok()?;
    // A dev server may answer a missing file with index.html.
    let html = resp.headers().get("content-type").ok().flatten().is_some_and(|t| t.starts_with("text/html"));
    if !resp.ok() || html {
        return None;
    }
    JsFuture::from(resp.text().ok()?).await.ok()?.as_string()
}

/// A fixture grammar's `options.json`, written by ui/scripts/stage-build.sh.
#[derive(serde::Deserialize)]
struct FixtureOptions {
    cap: Option<u64>,
    tokens: bool,
}

/// Loads fixture `name` into the state. On failure the state's run says why.
pub async fn load(state: AppState, name: String) {
    if let Err(why) = try_load(state, &name).await {
        leptos::logging::error!("fixture {name}: {why}");
        state.run.set(RunState { phase: RunPhase::Done(RunResult::Broken(why)), ..RunState::default() });
    }
}

async fn try_load(state: AppState, name: &str) -> Result<(), String> {
    if !NAMES.contains(&name) {
        return Err(format!("no fixture named {name:?}; there are {}", NAMES.join(", ")));
    }
    let json =
        fetch_text(&format!("fixtures/golden/{name}.json")).await.ok_or("the golden file didn't load")?;
    let doc: TraceDoc =
        serde_json::from_str(&json).map_err(|e| format!("the golden file didn't decode: {e}"))?;
    let dir = format!("fixtures/grammars/{name}");
    let source =
        fetch_text(&format!("{dir}/UserParser.hs.txt")).await.ok_or("the grammar's source didn't load")?;
    let examples = fetch_text(&format!("{dir}/examples.json")).await.ok_or("examples.json didn't load")?;
    let examples: Vec<String> =
        serde_json::from_str(&examples).map_err(|e| format!("examples.json didn't decode: {e}"))?;
    let options = fetch_text(&format!("{dir}/options.json")).await.ok_or("options.json didn't load")?;
    let options: FixtureOptions =
        serde_json::from_str(&options).map_err(|e| format!("options.json didn't decode: {e}"))?;
    let (cap, tokens) = (options.cap, options.tokens);
    state.source.set(source);
    state.set_example_texts(examples);
    state.options.update(|o| {
        o.cap = cap;
        o.tokens = tokens;
    });
    state.trace_run.set(TraceRun {
        ids: state.examples.with_untracked(|ex| ex.iter().map(|e| e.id).collect()),
        limit: state.options.with_untracked(|o| o.limit),
        cap: state.options.with_untracked(|o| o.cap),
    });
    state.last_trace.set(Some(doc.clone()));
    state.run.set(RunState { phase: RunPhase::Done(RunResult::Trace(doc)), ..RunState::default() });
    Ok(())
}
