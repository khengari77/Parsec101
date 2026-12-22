//! Runs the parser: wraps `worker_client::web::Client` and is the only
//! writer of `run`, `last_trace`, `stale` and `problem` (ui/CONTRACT.md,
//! "Data flow"). Owned by agent C.
//!
//! When to run is `edit-timing`'s [`Scheduler`]: test-string and option
//! edits run after a short pause (the worker skips the compile), code edits
//! after a longer one; one run at a time; the last good trace stays on
//! screen, marked stale, until a newer one replaces it; an error from a state
//! the user has already left is never shown.
//!
//! One rule is added on top (`supersede.rs`): a run that has been in the
//! harness for longer than [`SUPERSEDE_AFTER_MS`](crate::supersede::SUPERSEDE_AFTER_MS) while a newer state waits
//! is cancelled, so a looping parser doesn't make the fix wait for the
//! timeout; a compile well past the slowest seen, for a module the user has
//! since edited, is terminated with its worker, since Ctrl-C would wait
//! for it.
//!
//! Everything runs on the page's one thread. The client's callbacks only
//! queue a microtask, so nothing here is re-entered while it holds the
//! runtime's `RefCell`.

use crate::raw::Raw;
use crate::state::{AppState, Options, RunPhase, RunResult, RunState, TraceRun};
use crate::supersede::{Act, InFlight, RUN_TIMEOUT_MS, RecentCompiles};
use crate::trace::Refused;
use edit_timing::{
    Edit, Millis, Outcome as Ended, RunKind, Scheduler, Snapshot, StartRun, SyntaxHint, Timing,
};
use leptos::prelude::*;
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use wasm_bindgen::JsCast;
use worker_client::protocol::{CrashKind, Engine, Outcome, RunOptions};
use worker_client::supervisor::{Answer, Config, Request, Status};
use worker_client::web::Client;

/// The last answer, for debugging (status panel), formatted only while the
/// panel is open: pretty-printing every answer, with its trace of megabytes
/// escaped inside, cost as much as decoding it. Its trace is kept only while
/// the panel is open too ([`Raw`]).
/// The default has no answer and the panel closed.
#[derive(Clone, Copy, Default)]
pub struct RawAnswer {
    /// The answer.
    pub answer: RwSignal<Option<Raw>>,
    /// Whether the panel is open.
    pub open: RwSignal<bool>,
}

/// Live figures for the status bar while a run is in flight. Kept out of
/// `AppState::run` so the 10 Hz tick doesn't wake every panel.
#[derive(Clone, Copy)]
pub struct RunClock {
    /// Milliseconds since the worker took the run (boot excluded), while
    /// one is in flight.
    pub elapsed: RwSignal<Option<f64>>,
}

/// Set, to what the worker said, once a recycle's replacement failed to
/// load: the site was most likely redeployed since the page was opened. The
/// worker in use carries on, so it is a notice in the status bar, not a
/// failed run. Absent in fixture mode.
#[derive(Clone, Copy)]
pub struct RuntimeNotice(pub RwSignal<Option<String>>);

/// What the status bar may ask of the runtime. Absent in fixture mode.
#[derive(Clone, Copy)]
pub struct RunControl {
    /// Cancel the run in flight: `control.cancel.notify()`.
    pub cancel: Trigger,
}

/// How long a cancelled run may take to stop before its worker is
/// terminated. A cancel waits for a compile in progress, so this must cover
/// a slow one; terminating costs a boot and a cold compile.
const CANCEL_GRACE_MS: u64 = 4_000;

/// A first boot (fetching the 3 MB wasm, loading base and parsec) takes
/// about this long: 0.6 to 0.9 s in Phase 0, 5.4 s on the slow laptop. The
/// boot progress is an estimate against it, because the worker reports
/// nothing until it is ready.
const BOOT_EXPECTED_MS: f64 = 3_000.0;

/// The status bar's clock ticks this often while a run is in flight.
const TICK_MS: u64 = 100;

/// A run the scheduler predicted as examples-only is shown as compiling if
/// the worker hasn't said it holds the module this long after taking it: the
/// worker was replaced (recycled, terminated, or killed when a cancel's
/// grace ran out) and is importing it again. A worker that holds it says so
/// within milliseconds.
const KEPT_MODULE_SAYS_WITHIN_MS: f64 = 300.0;

/// `path` resolved against the page's URL.
fn url(path: &str) -> String {
    let base = web_sys::window().and_then(|w| w.location().href().ok()).unwrap_or_default();
    web_sys::Url::new_with_base(path, &base).map(|u| u.href()).unwrap_or_else(|_| path.to_owned())
}

/// The URL of a staged asset (`worker`, `build` or `harness`): the content of
/// `<meta name="p101-NAME">`, which `ui/scripts/stage-build.sh` writes into
/// index.html. The path has a hash of the asset's content in it, so a page
/// never runs with a worker, MicroHs build or harness from another deploy.
fn staged(name: &str) -> String {
    let content = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(&format!("meta[name=p101-{name}]")).ok().flatten())
        .and_then(|m| m.get_attribute("content"));
    // Without the meta (a site stage-build.sh didn't stage) the worker gets a
    // URL that fails to load, and says so.
    url(&content.unwrap_or_else(|| format!("{name}-not-staged")))
}

/// The engine the site serves: the MicroHs web build and the harness (as
/// `.txt`, a type every static host serves).
fn engine() -> Engine {
    Engine {
        id: "parsec-traced".into(),
        build_url: staged("build"),
        harness_url: staged("harness"),
        harness_version: 1,
    }
}

fn run_options(o: &Options) -> RunOptions {
    RunOptions { limit: o.limit, cap: o.cap, tokens: o.tokens.then_some(true), ..RunOptions::default() }
}

/// `performance.now()`, in milliseconds (`Date.now()` if there is none).
fn clock() -> f64 {
    let global = js_sys::global();
    let now = js_sys::Reflect::get(&global, &"performance".into()).ok().and_then(|perf| {
        let f = js_sys::Reflect::get(&perf, &"now".into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
        f.call0(&perf).ok()?.as_f64()
    });
    now.unwrap_or_else(js_sys::Date::now)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a positive time in milliseconds, far below 2^53"
)]
fn millis(t: f64) -> Millis {
    t.max(0.0) as Millis
}

/// The editors' state as the scheduler's keys; the test strings' key is
/// [`crate::shell::examples_key`].
fn snapshot(state: AppState) -> Snapshot {
    let source = state.source.with_untracked(|s| {
        let mut h = DefaultHasher::new();
        s.hash(&mut h);
        h.finish()
    });
    let examples = state.examples.with_untracked(|ex| {
        let options = state.options.with_untracked(|o| (o.limit, o.cap, o.tokens));
        crate::shell::examples_key(ex.iter().map(|e| (e.id, e.text.as_str())), options)
    });
    Snapshot { source, examples }
}

fn request(state: AppState) -> Request {
    Request {
        source: state.source.get_untracked(),
        examples: state.examples.with_untracked(|ex| ex.iter().map(|e| e.text.clone()).collect()),
        options: state.options.with_untracked(run_options),
    }
}

/// The run in flight.
struct Flight {
    /// The scheduler's id.
    sid: edit_timing::RunId,
    /// The worker client's id.
    cid: Option<worker_client::protocol::RunId>,
    snapshot: Snapshot,
    kind: RunKind,
    /// When it was handed to the client.
    requested: f64,
    /// When the worker took it (the client had stopped booting).
    sent: Option<f64>,
    /// When the worker said the module compiled.
    compiled: Option<f64>,
    /// A cancel was sent for it.
    cancelling: bool,
    /// Its worker is being terminated.
    terminating: bool,
    /// The tabs and limit it was sent.
    on: TraceRun,
    /// The test strings it was sent, which its trace's rows must be.
    examples: Vec<String>,
}

/// A run that ended, kept while the scheduler shows it.
struct Finished {
    sid: edit_timing::RunId,
    cid: Option<worker_client::protocol::RunId>,
    result: RunResult,
    timings: serde_json::Map<String, serde_json::Value>,
    on: TraceRun,
}

/// What `state.run` shows, cheap to compare, so the signal is written only
/// when it changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Idle,
    Booting(Option<u8>),
    Compiling(edit_timing::RunId),
    Running(edit_timing::RunId),
    Results(edit_timing::RunId),
    Problem(edit_timing::RunId),
}

struct Runtime {
    state: AppState,
    raw: RawAnswer,
    clock: RunClock,
    client: Client,
    sched: Scheduler,
    /// The editors' keys, hashed again only after an edit.
    keys: crate::keys::Keys<Snapshot>,
    flight: Option<Flight>,
    /// The newest trace, and the newest error since it.
    results: Option<Finished>,
    problem: Option<Finished>,
    timer: Option<TimeoutHandle>,
    ticker: Option<IntervalHandle>,
    /// When the client was first seen booting, for the progress estimate.
    boot_seen: Option<f64>,
    /// The last few compiles, for the terminate limit
    /// ([`RecentCompiles::terminate_limit`]).
    compiles: RecentCompiles,
    /// A worker has compiled a module: the runtime's files loaded once, so a
    /// later load failure most likely means a deploy replaced them.
    loaded: bool,
    // What the signals hold, to write them only on a change.
    shown: Option<Shown>,
    trace_id: Option<edit_timing::RunId>,
    problem_id: Option<edit_timing::RunId>,
    stale: bool,
}

type Rt = Rc<RefCell<Runtime>>;

/// Boots the worker and runs the parser whenever the source, the examples
/// or the options change, or `state.run_now` is notified. Call once,
/// inside `App`.
pub fn start(state: AppState) {
    let raw = RawAnswer::default();
    provide_context(raw);
    let clock = RunClock { elapsed: RwSignal::new(None) };
    provide_context(clock);
    let control = RunControl { cancel: Trigger::new() };
    provide_context(control);
    let notice = RuntimeNotice(RwSignal::new(None));
    provide_context(notice);

    // The default heap (32M cells, about 448 MiB of wasm memory).
    let mut config = Config::new(engine());
    config.run_timeout = RUN_TIMEOUT_MS;
    config.cancel_grace = CANCEL_GRACE_MS;
    let client = Client::new(&staged("worker"), config);
    let keys = snapshot(state);
    let sched = Scheduler::new(Timing::default(), keys, SyntaxHint::Unknown);
    let rt: Rt = Rc::new(RefCell::new(Runtime {
        state,
        raw,
        clock,
        client,
        sched,
        keys: crate::keys::Keys::new(keys),
        flight: None,
        results: None,
        problem: None,
        timer: None,
        ticker: None,
        boot_seen: None,
        compiles: RecentCompiles::default(),
        loaded: false,
        shown: None,
        trace_id: None,
        problem_id: None,
        stale: false,
    }));

    // Edits. The effect only says that something changed; `sync` compares
    // keys, so a signal set to the same text starts nothing.
    let edits = rt.clone();
    Effect::new(move |_| {
        state.source.track();
        state.examples.track();
        state.options.track();
        edits.borrow_mut().keys.edited();
        step(&edits);
    });
    let run_now = rt.clone();
    Effect::new(move |first: Option<()>| {
        state.run_now.track();
        if first.is_some() {
            // Its notice may come before the edits effect hears of the
            // same click's edit, so hash now.
            run_now.borrow_mut().keys.edited();
            sync(&run_now);
            run_now.borrow_mut().sched.run_now();
            step(&run_now);
        }
    });
    let cancelling = rt.clone();
    Effect::new(move |first: Option<()>| {
        control.cancel.track();
        if first.is_some() {
            cancel(&cancelling);
        }
    });
    // A recycle's replacement that can't load: the status bar says so.
    rt.borrow().client.on_replacement_failed(Box::new(move |reason| notice.0.set(Some(reason))));
    step(&rt);
}

/// Tells the scheduler about any editor that changed since it last heard.
fn sync(rt: &Rt) {
    let mut r = rt.borrow_mut();
    let now = millis(clock());
    let current = r.sched.current();
    let state = r.state;
    let next = r.keys.get(|| snapshot(state));
    let source = state.source;
    crate::syntax::tell_source(&mut r.sched, now, next.source, || {
        source.with_untracked(|s| crate::parsecheck::parses(s))
    });
    if next.examples != current.examples {
        r.sched.edit(now, Edit::Examples { key: next.examples });
    }
}

/// The Cancel button: stops the run in flight, or the one waiting for a boot.
fn cancel(rt: &Rt) {
    let (client, cid) = {
        let mut r = rt.borrow_mut();
        let Some(f) = r.flight.as_mut() else { return };
        let Some(cid) = f.cid else { return };
        f.cancelling = true;
        (r.client.clone(), cid)
    };
    client.cancel(cid);
}

/// Does whatever is due: starts a run, cancels a superseded one, updates
/// the signals and sets the timers. Called after every event.
fn step(rt: &Rt) {
    sync(rt);
    let now = clock();
    let start = {
        let mut r = rt.borrow_mut();
        if r.flight.is_none() { r.sched.poll(millis(now)) } else { None }
    };
    if let Some(start) = start {
        launch(rt, start, now);
    }
    supersede(rt, now);
    render(rt, now);
    arm(rt, now);
}

fn launch(rt: &Rt, start: StartRun, now: f64) {
    let (client, req) = {
        let mut r = rt.borrow_mut();
        let req = request(r.state);
        r.flight = Some(Flight {
            sid: start.id,
            cid: None,
            snapshot: start.snapshot,
            kind: start.kind,
            requested: now,
            sent: None,
            compiled: None,
            cancelling: false,
            terminating: false,
            on: TraceRun {
                ids: r.state.examples.with_untracked(|ex| ex.iter().map(|e| e.id).collect()),
                limit: r.state.options.with_untracked(|o| o.limit),
                cap: r.state.options.with_untracked(|o| o.cap),
            },
            examples: req.examples.clone(),
        });
        (r.client.clone(), req)
    };
    let sid = start.id;
    let weak = Rc::downgrade(rt);
    let on_compiled = Box::new(move |ok: bool, cached: bool| {
        let weak = weak.clone();
        queue_microtask(move || {
            if let Some(rt) = weak.upgrade() {
                compiled(&rt, sid, ok, cached);
            }
        });
    });
    let weak = Rc::downgrade(rt);
    let on_done = Box::new(move |answer: Answer| {
        queue_microtask(move || {
            if let Some(rt) = weak.upgrade() {
                done(&rt, sid, answer);
            }
        });
    });
    let cid = client.run(req, on_compiled, on_done);
    if let Some(f) = rt.borrow_mut().flight.as_mut().filter(|f| f.sid == sid) {
        f.cid = Some(cid);
    }
}

fn compiled(rt: &Rt, sid: edit_timing::RunId, ok: bool, cached: bool) {
    {
        let mut r = rt.borrow_mut();
        let now = clock();
        let r = &mut *r;
        if let Some(f) = r.flight.as_mut().filter(|f| f.sid == sid) {
            let sent = *f.sent.get_or_insert(now);
            if ok {
                f.compiled = Some(now);
            }
            if !cached {
                r.compiles.record(now - sent);
            }
        }
        r.loaded = true;
        r.sched.compiled(sid, ok);
    }
    step(rt);
}

/// How an answer ends the run, for the scheduler and for the panels.
/// The trace is decoded here, once, into the `Arc` every panel shares; the
/// answer itself goes to the raw-answer panel. `sent` is the test strings
/// the run was sent: a trace whose rows aren't those is refused
/// ([`crate::trace::decode_run`]).
fn classify(answer: &Answer, sent: &[String]) -> (Ended, RunResult) {
    match answer {
        Answer::Done { outcome: Outcome::Run { json }, .. } => match crate::trace::decode_run(json, sent) {
            Ok(doc) => (Ended::Ran, RunResult::Trace(doc)),
            Err(Refused::Decode(e)) => {
                (Ended::RuntimeError, RunResult::Internal(format!("the trace didn't decode: {e}")))
            }
            Err(Refused::Rows) => {
                (Ended::RuntimeError, RunResult::Runtime(crate::trace::ROWS_REFUSED.into()))
            }
        },
        Answer::Done { outcome: Outcome::Compile { diagnostics, .. }, .. } => {
            (Ended::CompileError, RunResult::Compile(diagnostics.clone()))
        }
        Answer::Done { outcome: Outcome::RuntimeError { message, .. }, .. } => {
            (Ended::RuntimeError, RunResult::Runtime(message.clone()))
        }
        Answer::Done { outcome: Outcome::Rejected { diagnostics }, .. } => {
            (Ended::CompileError, RunResult::Rejected(diagnostics.clone()))
        }
        // A cancel, the user's or ours for a newer state. The worker keeps
        // its module, so the next test-string edit needs no compile. A
        // superseded run is for a state the user has left, so the scheduler
        // never shows it.
        Answer::Done { outcome: Outcome::Cancelled, .. } | Answer::Cancelled | Answer::Superseded => {
            (Ended::Cancelled, RunResult::Cancelled)
        }
        Answer::TimedOut => (Ended::Timeout, RunResult::TimedOut),
        Answer::Crashed { kind, reason } => (Ended::Crash, RunResult::Crashed(crash_message(*kind, reason))),
        Answer::Broken { reason, .. } => (Ended::Crash, RunResult::Broken(reason.clone())),
    }
}

pub use crate::shell::UPDATED;

/// Whether `answer` failed because the runtime's files didn't load, or a
/// worker spoke another protocol: what a deploy under the page looks like.
fn load_failed(answer: &Answer) -> bool {
    matches!(
        answer,
        Answer::Crashed { kind: CrashKind::Load | CrashKind::Protocol, .. }
            | Answer::Broken { kind: Some(CrashKind::Load | CrashKind::Protocol), .. }
    )
}

/// `result` with a hint to reload ([`crate::shell::with_update_hint`]).
fn update_hint(result: RunResult, load: bool, loaded: bool) -> RunResult {
    match result {
        RunResult::Broken(m) => RunResult::Broken(crate::shell::with_update_hint(&m, true, load, loaded)),
        RunResult::Crashed(m) => RunResult::Crashed(crate::shell::with_update_hint(&m, false, load, loaded)),
        other => other,
    }
}

fn crash_message(kind: CrashKind, reason: &str) -> String {
    let why = match kind {
        CrashKind::Oom => "it ran out of memory",
        CrashKind::Stack => {
            "its stack overflowed (recursion too deep, such as foldr over millions of elements)"
        }
        CrashKind::Trap | CrashKind::Exit => "the runtime stopped",
        CrashKind::Load => "the runtime failed to load",
        CrashKind::Protocol | CrashKind::Internal => "the worker failed",
    };
    format!("{why} ({reason})")
}

#[allow(clippy::cast_possible_truncation, reason = "milliseconds, rounded")]
fn ms(t: f64) -> serde_json::Value {
    serde_json::Value::from(t.round() as i64)
}

fn done(rt: &Rt, sid: edit_timing::RunId, answer: Answer) {
    {
        let mut r = rt.borrow_mut();
        let Some(f) = r.flight.take_if(|f| f.sid == sid) else { return };
        let now = clock();
        // The worker's own timings when it answered (write, compile, run,
        // total, inside the worker); otherwise measured here. The wait for a
        // booting worker is only known here.
        let sent = f.sent.unwrap_or(f.requested);
        let mut timings = match &answer {
            Answer::Done { timings, .. } if !timings.is_empty() => timings.clone(),
            _ => {
                let mut t = serde_json::Map::new();
                if let Some(c) = f.compiled {
                    t.insert("compile".into(), ms(c - sent));
                    t.insert("run".into(), ms(now - c));
                } else {
                    t.insert("run".into(), ms(now - sent));
                }
                t.insert("total".into(), ms(now - sent));
                t
            }
        };
        if sent - f.requested >= 1.0 {
            timings.insert("boot".into(), ms(sent - f.requested));
        }
        let load = load_failed(&answer);
        let (ended, result) = classify(&answer, &f.examples);
        r.raw.answer.set(Some(Raw::new(answer, r.raw.open.get_untracked())));
        let result = update_hint(result, load, r.loaded);
        r.sched.finished(sid, ended);
        let fin = Finished { sid, cid: f.cid, result, timings, on: f.on };
        if ended == Ended::Ran {
            r.results = Some(fin);
            r.problem = None;
        } else {
            r.problem = Some(fin);
        }
    }
    // After the first answer, so it doesn't compete with the worker's boot;
    // loads once. `step` then hands its answer to the pending edit.
    let weak = Rc::downgrade(rt);
    crate::parsecheck::load(move || {
        if let Some(rt) = weak.upgrade() {
            step(&rt);
        }
    });
    step(rt);
}

/// Ends the run in flight early if the editors hold a newer state that is
/// due to run ([`crate::supersede::decide`]).
fn supersede(rt: &Rt, now: f64) {
    let (client, cid, act) = {
        let mut r = rt.borrow_mut();
        let r = &mut *r;
        let booting = r.client.status() == Status::Booting;
        let current = r.sched.current();
        let due = r.sched.due_at().is_some_and(|t| t <= millis(now));
        let terminate_after = r.compiles.terminate_limit();
        let Some(f) = r.flight.as_mut() else { return };
        let Some(cid) = f.cid else { return };
        if f.snapshot == current || !due {
            return;
        }
        let seen = InFlight {
            source: f.snapshot.source,
            sent: f.sent,
            compiled: f.compiled,
            cancelling: f.cancelling,
            terminating: f.terminating,
            terminate_after,
        };
        let act = crate::supersede::decide(&seen, current.source, booting, now);
        match act {
            Act::Leave => return,
            Act::Cancel => f.cancelling = true,
            Act::Terminate => {
                f.terminating = true;
                if let Some(sent) = f.sent {
                    r.compiles.record_terminated(now - sent);
                }
            }
        }
        (r.client.clone(), cid, act)
    };
    if act == Act::Terminate { client.terminate(cid) } else { client.cancel(cid) }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 95")]
fn boot_progress(elapsed: f64) -> u8 {
    (95.0 * (1.0 - (-elapsed / BOOT_EXPECTED_MS).exp())).round() as u8
}

/// Writes the signals from the scheduler's view, each only when it changes.
fn render(rt: &Rt, now: f64) {
    let mut r = rt.borrow_mut();
    let status = r.client.status();
    if status == Status::Booting {
        r.boot_seen.get_or_insert(now);
    } else {
        r.boot_seen = None;
        if let Some(f) = r.flight.as_mut() {
            f.sent.get_or_insert(now);
        }
    }
    let view = r.sched.view();
    let problem_id = view.problem.map(|p| p.id).filter(|id| r.problem.as_ref().is_some_and(|f| f.sid == *id));
    let trace_id = view.results.map(|s| s.id).filter(|id| r.results.as_ref().is_some_and(|f| f.sid == *id));
    let shown = match (&r.flight, problem_id, trace_id) {
        (Some(_), ..) if status == Status::Booting => {
            Shown::Booting(Some(boot_progress(now - r.boot_seen.unwrap_or(now))))
        }
        (Some(f), ..)
            if f.compiled.is_none()
                && (f.kind == RunKind::Compile
                    || f.sent.is_some_and(|s| now - s > KEPT_MODULE_SAYS_WITHIN_MS)) =>
        {
            Shown::Compiling(f.sid)
        }
        (Some(f), ..) => Shown::Running(f.sid),
        (None, Some(id), _) => Shown::Problem(id),
        (None, None, Some(id)) => Shown::Results(id),
        (None, None, None) => Shown::Idle,
    };
    let state = r.state;
    let elapsed = r.flight.as_ref().and_then(|f| f.sent).map(|t| now - t);
    if r.clock.elapsed.get_untracked() != elapsed {
        r.clock.elapsed.set(elapsed);
    }
    if trace_id.is_some() && trace_id != r.trace_id {
        r.trace_id = trace_id;
        if let Some(Finished { result: RunResult::Trace(doc), on, .. }) = &r.results {
            state.trace_run.set(on.clone());
            state.last_trace.set(Some(Arc::clone(doc)));
        }
    }
    let stale = view.results.is_some_and(|s| s.stale);
    if stale != r.stale {
        r.stale = stale;
        state.stale.set(stale);
    }
    if problem_id != r.problem_id {
        r.problem_id = problem_id;
        state.problem.set(problem_id.and_then(|_| r.problem.as_ref().map(|f| f.result.clone())));
    }
    if r.shown == Some(shown) {
        return;
    }
    r.shown = Some(shown);
    let cid = r.flight.as_ref().and_then(|f| f.cid);
    let in_flight = |phase| RunState { phase, id: cid, ..RunState::default() };
    let finished = |f: &Option<Finished>| {
        f.as_ref().map(|f| RunState {
            phase: RunPhase::Done(f.result.clone()),
            id: f.cid,
            timings: f.timings.clone(),
        })
    };
    let run = match shown {
        Shown::Idle => Some(RunState::default()),
        Shown::Booting(progress) => Some(in_flight(RunPhase::Booting { progress })),
        Shown::Compiling(_) => Some(in_flight(RunPhase::Compiling)),
        Shown::Running(_) => Some(in_flight(RunPhase::Running)),
        Shown::Results(_) => finished(&r.results),
        Shown::Problem(_) => finished(&r.problem),
    };
    if let Some(run) = run {
        state.run.set(run);
    }
}

/// Sets the scheduler's timer, and the tick while a run is in flight.
fn arm(rt: &Rt, now: f64) {
    let mut r = rt.borrow_mut();
    if let Some(t) = r.timer.take() {
        t.clear();
    }
    if r.flight.is_some() {
        if r.ticker.is_none() {
            let weak = Rc::downgrade(rt);
            r.ticker = set_interval_with_handle(
                move || {
                    if let Some(rt) = weak.upgrade() {
                        step(&rt);
                    }
                },
                Duration::from_millis(TICK_MS),
            )
            .ok();
        }
    } else if let Some(t) = r.ticker.take() {
        t.clear();
    }
    if let Some(at) = r.sched.next_wakeup() {
        let delay = at.saturating_sub(millis(now)).max(1);
        let weak = Rc::downgrade(rt);
        r.timer = set_timeout_with_handle(
            move || {
                if let Some(rt) = weak.upgrade() {
                    step(&rt);
                }
            },
            Duration::from_millis(delay),
        )
        .ok();
    }
}
