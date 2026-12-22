//! Protocol v1 between the worker client and the runtime worker
//! (`runtime/worker/`). The reference is `docs/runtime-protocol.md`.
//!
//! Every message is one JSON object with `"protocol": 1` and a `type`. Fields
//! this side doesn't know are ignored, so a later minor change can add them;
//! a message with another `protocol` number is a [`DecodeError::Version`],
//! not a malformed one, so the client can report a stale bundle cleanly.
//! `runtime/protocol/fixtures/` holds one example of every message, and both
//! these types and the JavaScript side are tested against it.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The protocol version this crate speaks.
pub const PROTOCOL: u32 = 1;

/// Identifies one run. Positive, and increasing for the life of the client.
pub type RunId = u64;

/// What the worker should load: today the traced parsec build with harness
/// version 1 (Text.Parsec.Trace.Run). The runtime passes its JSON through
/// without looking inside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    /// A name for the build, echoed in `ready`.
    pub id: String,
    /// Where `mhs-embed.js` and `mhs-embed.wasm` are, ending in `/`.
    pub build_url: String,
    /// Where the harness source (`Harness.hs`) is.
    pub harness_url: String,
    /// Which harness I/O the worker's engine adapter speaks.
    pub harness_version: u32,
}

/// The engine as the worker reports it in `ready`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    /// The `id` from `init`.
    pub id: String,
    /// The harness version the worker loaded.
    pub harness_version: u32,
}

/// Options passed to the engine with a run. Unknown options are kept, so the
/// engine (not the runtime) decides what they mean.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunOptions {
    /// How many characters of each `show`n value to keep; 0 keeps all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// The trace's event cap (harness version 1); none means its default, 2000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<u64>,
    /// Whether the trace records token events (harness version 1); none
    /// means no.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<bool>,
    /// Engine options this crate doesn't name.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// A message from the main thread to the worker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToWorker {
    /// Sent once, first. The worker loads MicroHs only after it.
    #[serde(rename_all = "camelCase")]
    Init {
        /// MicroHs's heap in cells, as `+RTS -H` takes it: `32M`.
        heap: String,
        /// MicroHs's evaluation stack in slots, as `+RTS -K` takes it:
        /// `4M`. MicroHs's own default when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack: Option<String>,
        /// What to load.
        engine: Engine,
    },
    /// Compile the source if it changed since the last good compile, then
    /// run the harness on the examples.
    #[serde(rename_all = "camelCase")]
    Run {
        /// The run's id; the answer carries it.
        run_id: RunId,
        /// The user's module.
        source: String,
        /// The test strings.
        examples: Vec<String>,
        /// Options for the engine.
        #[serde(default)]
        options: RunOptions,
    },
    /// Stop that run if it is still going. Ignored for any other run.
    #[serde(rename_all = "camelCase")]
    Cancel {
        /// The run to stop.
        run_id: RunId,
    },
}

/// A message from the worker to the main thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FromWorker {
    /// The worker has booted and takes runs.
    #[serde(rename_all = "camelCase")]
    Ready {
        /// From the worker's start to this message.
        boot_ms: f64,
        /// The engine it loaded.
        engine: EngineInfo,
        /// The heap it booted with.
        heap: String,
        /// The stack it booted with, if `init` set one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stack: Option<String>,
        /// The size of the wasm memory after booting.
        memory_bytes: u64,
    },
    /// Compiling ended, before the harness runs. When the worker already
    /// held the module and skipped the import, sent with `cached`.
    #[serde(rename_all = "camelCase")]
    Compiled {
        /// The run.
        run_id: RunId,
        /// Whether the module compiled.
        ok: bool,
        /// The import was skipped: nothing was compiled.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cached: bool,
    },
    /// The run's answer. Every run gets exactly one, unless the worker dies.
    #[serde(rename_all = "camelCase")]
    Result {
        /// The run.
        run_id: RunId,
        /// What happened.
        #[serde(flatten)]
        outcome: Outcome,
        /// Milliseconds spent in each part (`write`, `compile`, `run`,
        /// `total`), whichever happened.
        timings: serde_json::Map<String, serde_json::Value>,
    },
    /// The runtime is gone; the client must replace this worker.
    Crash {
        /// Why, as a category.
        kind: CrashKind,
        /// Why, as the runtime said it.
        reason: String,
    },
}

/// How a run ended, as the worker reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "kebab-case")]
pub enum Outcome {
    /// The harness ran; its JSON, unparsed.
    Run {
        /// The harness's JSON document.
        json: String,
    },
    /// The module didn't compile.
    Compile {
        /// The errors, parsed from MicroHs's output.
        diagnostics: Vec<Diagnostic>,
        /// What the compiler printed.
        output: Vec<String>,
    },
    /// The harness ended without a document it could take: it couldn't read
    /// an `ex/` file, an exception it doesn't catch ended it, or the
    /// document's head wasn't a trace of this version. (Its rows the worker
    /// doesn't read: the UI's decode refuses a document whose rows aren't
    /// the test strings it sent.) A parser that throws (`error`,
    /// `undefined`, `head []`) isn't one: that example has status
    /// `exception` in a [`Outcome::Run`] document.
    RuntimeError {
        /// The exception's message.
        message: String,
        /// What the run printed.
        output: Vec<String>,
    },
    /// The source guard refused the module before compiling.
    Rejected {
        /// Where, and why.
        diagnostics: Vec<Diagnostic>,
    },
    /// Stopped by a `cancel`.
    Cancelled,
}

/// One compiler or guard message. Lines and columns count from 1; MicroHs
/// gives some errors without a location.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// The line, from 1.
    pub line: Option<u32>,
    /// The column, from 1.
    pub column: Option<u32>,
    /// The message.
    pub message: String,
}

/// Why a worker died.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CrashKind {
    /// MicroHs ran out of heap.
    Oom,
    /// MicroHs's stack overflowed (deep recursion, `foldr` over a long list).
    Stack,
    /// The wasm trapped (`unreachable`, an emscripten abort).
    Trap,
    /// The runtime exited.
    Exit,
    /// The scripts or the harness failed to load.
    Load,
    /// The other side speaks another protocol version.
    Protocol,
    /// The worker's own code failed.
    Internal,
}

/// Why a message couldn't be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The message names another protocol version.
    Version(u64),
    /// The message is malformed.
    Invalid(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Version(v) => write!(f, "protocol {v}, this side speaks {PROTOCOL}"),
            Self::Invalid(why) => write!(f, "invalid message: {why}"),
        }
    }
}

impl std::error::Error for DecodeError {}

#[derive(Serialize)]
struct Out<'a, T> {
    protocol: u32,
    #[serde(flatten)]
    body: &'a T,
}

/// Encodes a message to the worker as JSON.
#[must_use]
pub fn encode(msg: &ToWorker) -> String {
    // A `ToWorker` has only strings, numbers, lists and maps with string keys,
    // which serde_json always encodes.
    serde_json::to_string(&Out { protocol: PROTOCOL, body: msg }).unwrap_or_default()
}

/// Decodes a message from the worker.
///
/// # Errors
/// [`DecodeError::Version`] for another protocol version,
/// [`DecodeError::Invalid`] for anything malformed.
pub fn decode_from_worker(json: &str) -> Result<FromWorker, DecodeError> {
    decode_from_worker_with(json, None)
}

/// Decodes a message from the worker whose `json` field, the trace of a
/// `run` result, was taken out and passed apart as `trace`. The trace can be
/// megabytes: the client reads it straight from the posted object and moves
/// it into the message, instead of escaping it into `text` and unescaping it
/// again. `trace` of `None` is [`decode_from_worker`].
///
/// # Errors
/// As [`decode_from_worker`].
pub fn decode_from_worker_with(text: &str, trace: Option<String>) -> Result<FromWorker, DecodeError> {
    let mut value = head(text)?;
    // serde copies every string of a flattened field (`outcome`), so the
    // trace goes in after decoding, in the place of an empty one.
    if let (Some(_), Some(o)) = (&trace, value.as_object_mut()) {
        o.insert("json".into(), serde_json::Value::String(String::new()));
    }
    let mut msg: FromWorker =
        serde_json::from_value(value).map_err(|e| DecodeError::Invalid(e.to_string()))?;
    check_from_worker(&msg)?;
    if let (Some(trace), FromWorker::Result { outcome: Outcome::Run { json }, .. }) = (trace, &mut msg) {
        *json = trace;
    }
    Ok(msg)
}

/// Decodes a message to the worker. The client never needs this; it is here
/// so the fixtures can check both directions from Rust.
///
/// # Errors
/// As [`decode_from_worker`].
pub fn decode_to_worker(json: &str) -> Result<ToWorker, DecodeError> {
    let value = head(json)?;
    let msg: ToWorker = serde_json::from_value(value).map_err(|e| DecodeError::Invalid(e.to_string()))?;
    check_to_worker(&msg)?;
    Ok(msg)
}

/// Parses the JSON and checks `protocol`, leaving the rest to serde.
fn head(json: &str) -> Result<serde_json::Value, DecodeError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| DecodeError::Invalid(e.to_string()))?;
    match value.get("protocol").and_then(serde_json::Value::as_u64) {
        Some(p) if p == u64::from(PROTOCOL) => Ok(value),
        Some(p) => Err(DecodeError::Version(p)),
        None => Err(DecodeError::Invalid("protocol must be a whole number".into())),
    }
}

/// Whether `heap` is what `+RTS -H` (and `-K`) take: a whole number of
/// cells (or stack slots), optionally in K or M.
#[must_use]
pub fn valid_heap(heap: &str) -> bool {
    let digits = heap.strip_suffix(['K', 'M']).unwrap_or(heap);
    !digits.is_empty() && !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit())
}

fn invalid(why: &str) -> DecodeError {
    DecodeError::Invalid(why.into())
}

/// The largest run id: JavaScript's largest safe integer, 2^53 - 1, so both
/// sides read every id the same.
pub const MAX_RUN_ID: RunId = (1 << 53) - 1;

fn check_run_id(id: RunId) -> Result<(), DecodeError> {
    if id == 0 {
        Err(invalid("runId must be positive"))
    } else if id > MAX_RUN_ID {
        Err(invalid("runId must be at most 2^53 - 1"))
    } else {
        Ok(())
    }
}

fn check_diagnostics(ds: &[Diagnostic]) -> Result<(), DecodeError> {
    if ds.iter().any(|d| d.line == Some(0) || d.column == Some(0)) {
        return Err(invalid("lines and columns count from 1"));
    }
    Ok(())
}

fn check_timings(t: &serde_json::Map<String, serde_json::Value>) -> Result<(), DecodeError> {
    if t.values().all(serde_json::Value::is_number) {
        Ok(())
    } else {
        Err(invalid("timings must be numbers"))
    }
}

fn check_to_worker(msg: &ToWorker) -> Result<(), DecodeError> {
    match msg {
        ToWorker::Init { heap, .. } if !valid_heap(heap) => Err(invalid("heap must look like 32M")),
        ToWorker::Init { stack: Some(stack), .. } if !valid_heap(stack) => {
            Err(invalid("stack must look like 4M"))
        }
        ToWorker::Init { .. } => Ok(()),
        ToWorker::Run { run_id, .. } | ToWorker::Cancel { run_id } => check_run_id(*run_id),
    }
}

fn check_from_worker(msg: &FromWorker) -> Result<(), DecodeError> {
    match msg {
        FromWorker::Ready { boot_ms, heap, stack, .. } => {
            if !boot_ms.is_finite() || *boot_ms < 0.0 {
                return Err(invalid("bootMs must be 0 or more"));
            }
            if !valid_heap(heap) || !stack.as_deref().is_none_or(valid_heap) {
                return Err(invalid("heap and stack must look like 32M"));
            }
            Ok(())
        }
        FromWorker::Compiled { run_id, .. } => check_run_id(*run_id),
        FromWorker::Result { run_id, outcome, timings } => {
            check_run_id(*run_id)?;
            check_timings(timings)?;
            match outcome {
                Outcome::Compile { diagnostics, .. } | Outcome::Rejected { diagnostics } => {
                    check_diagnostics(diagnostics)
                }
                Outcome::Run { .. } | Outcome::RuntimeError { .. } | Outcome::Cancelled => Ok(()),
            }
        }
        FromWorker::Crash { .. } => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heap_format() {
        for ok in ["32M", "1", "512K", "24000000"] {
            assert!(valid_heap(ok), "{ok}");
        }
        for bad in ["", "M", "032M", "32G", "3.2M", "32m", "-1", "lots"] {
            assert!(!valid_heap(bad), "{bad}");
        }
    }

    #[test]
    fn encode_has_protocol_and_type() {
        let s = encode(&ToWorker::Cancel { run_id: 3 });
        assert_eq!(s, r#"{"protocol":1,"type":"cancel","runId":3}"#);
    }
}
