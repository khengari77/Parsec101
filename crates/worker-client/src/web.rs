//! The browser shell: carries out the [`Supervisor`]'s commands with real
//! Web Workers and timers, and feeds it what the workers send. Thin on
//! purpose: every decision is the supervisor's, which is tested natively;
//! the Playwright tests (`runtime/e2e/`) cover this layer.
//!
//! Callbacks run with no borrow held, so a callback may call back into the
//! client (start a new run when one finishes, for example). Commands are
//! carried out in the order the supervisor gave them: those that a callback
//! causes wait until the batch in progress is done.
//!
//! Dropping the last clone of a [`Client`] terminates its workers.

use crate::protocol::{CrashKind, DecodeError, RunId, decode_from_worker_with, encode};
use crate::supervisor::{Answer, Command, Config, Millis, ReadyInfo, Request, Status, Supervisor, WorkerId};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// Called with whether the run's module compiled, and whether the worker
/// already held it and skipped the import, before its answer.
pub type OnCompiled = Box<dyn FnMut(bool, bool)>;
/// Called once with the run's answer.
pub type OnDone = Box<dyn FnOnce(Answer)>;
/// Called once if a recycle's replacement failed to load
/// ([`Command::ReplacementFailed`]), with what it said.
pub type OnReplacementFailed = Box<dyn FnMut(String)>;

struct LiveWorker {
    worker: web_sys::Worker,
    // Kept alive as long as the worker; dropped when it is terminated.
    _on_message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_error: Closure<dyn FnMut(web_sys::Event)>,
}

struct Inner {
    sup: Supervisor,
    worker_url: String,
    workers: HashMap<WorkerId, LiveWorker>,
    compiled: HashMap<RunId, OnCompiled>,
    done: HashMap<RunId, OnDone>,
    on_replacement_failed: Option<OnReplacementFailed>,
    timer: Option<(f64, Closure<dyn FnMut()>)>,
    /// Commands not yet carried out, and whether `exec` is carrying them out.
    queue: VecDeque<Command>,
    draining: bool,
    me: Weak<RefCell<Inner>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        for (_, w) in self.workers.drain() {
            w.worker.set_onmessage(None);
            w.worker.set_onerror(None);
            w.worker.terminate();
        }
        if let (Some((handle, _)), Some(clear)) = (self.timer.take(), global_fn("clearTimeout")) {
            let _ = clear.call1(&JsValue::NULL, &JsValue::from_f64(handle));
        }
    }
}

/// The worker client: one supervisor and its workers.
#[derive(Clone)]
pub struct Client {
    inner: Rc<RefCell<Inner>>,
}

/// Milliseconds on a monotonic clock (`performance.now()`, which a change
/// of the system clock doesn't move), as the supervisor's clock.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "performance.now() is positive milliseconds, far below 2^53"
)]
fn now() -> Millis {
    let perf = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("performance"))
        .ok()
        .and_then(|p| p.dyn_into::<web_sys::Performance>().ok());
    match perf {
        Some(p) => p.now() as Millis,
        None => js_sys::Date::now() as Millis,
    }
}

fn global_fn(name: &str) -> Option<js_sys::Function> {
    js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str(name)).ok()?.dyn_into().ok()
}

impl Client {
    /// Starts the client and its first worker, from the worker script at
    /// `worker_url` (`runtime/worker/worker.js`, served with its siblings).
    #[must_use]
    pub fn new(worker_url: &str, config: Config) -> Self {
        let (sup, cmds) = Supervisor::new(config, now());
        let inner = Rc::new_cyclic(|me| {
            RefCell::new(Inner {
                sup,
                worker_url: worker_url.to_owned(),
                workers: HashMap::new(),
                compiled: HashMap::new(),
                done: HashMap::new(),
                on_replacement_failed: None,
                timer: None,
                queue: VecDeque::new(),
                draining: false,
                me: me.clone(),
            })
        });
        exec(&inner, cmds);
        Self { inner }
    }

    /// Requests a run. `on_done` is called exactly once with its answer.
    pub fn run(&self, req: Request, on_compiled: OnCompiled, on_done: OnDone) -> RunId {
        let (id, cmds) = {
            let mut inner = self.inner.borrow_mut();
            let (id, cmds) = inner.sup.run(now(), req);
            inner.compiled.insert(id, on_compiled);
            inner.done.insert(id, on_done);
            (id, cmds)
        };
        exec(&self.inner, cmds);
        id
    }

    /// Cancels a run; its answer still comes through its `on_done`.
    pub fn cancel(&self, run: RunId) {
        let cmds = self.inner.borrow_mut().sup.cancel(now(), run);
        exec(&self.inner, cmds);
    }

    /// Ends a run by terminating its worker (see [`Supervisor::terminate`]);
    /// its answer still comes through its `on_done`.
    pub fn terminate(&self, run: RunId) {
        let cmds = self.inner.borrow_mut().sup.terminate(now(), run);
        exec(&self.inner, cmds);
    }

    /// Changes the settings (see [`Supervisor::set_config`]).
    pub fn set_config(&self, config: Config) {
        let cmds = self.inner.borrow_mut().sup.set_config(now(), config);
        exec(&self.inner, cmds);
    }

    /// Sets what to call if a recycle's replacement fails to load (most
    /// likely, the site was redeployed since the page was opened).
    pub fn on_replacement_failed(&self, f: OnReplacementFailed) {
        self.inner.borrow_mut().on_replacement_failed = Some(f);
    }

    /// Where the runtime stands.
    #[must_use]
    pub fn status(&self) -> Status {
        self.inner.borrow().sup.status()
    }

    /// Starts over after [`Status::Broken`] (a "Retry" button); does
    /// nothing otherwise.
    pub fn restart(&self) {
        let cmds = self.inner.borrow_mut().sup.restart(now());
        exec(&self.inner, cmds);
    }

    /// What the active worker said when it booted, once it has.
    #[must_use]
    pub fn ready_info(&self) -> Option<ReadyInfo> {
        self.inner.borrow().sup.ready_info().cloned()
    }

    /// The workers that are alive.
    #[must_use]
    pub fn workers(&self) -> Vec<WorkerId> {
        self.inner.borrow().sup.workers()
    }
}

/// Carries out commands, after any queued before them. Borrows `inner`
/// only briefly for each, so the callbacks run with nothing borrowed; a
/// callback that calls into the client only queues more commands, which this
/// loop then carries out in order.
fn exec(inner: &Rc<RefCell<Inner>>, cmds: Vec<Command>) {
    {
        let mut i = inner.borrow_mut();
        i.queue.extend(cmds);
        if i.draining {
            return;
        }
        i.draining = true;
    }
    loop {
        let Some(cmd) = inner.borrow_mut().queue.pop_front() else { break };
        run_command(inner, cmd);
    }
    inner.borrow_mut().draining = false;
    arm_timer(inner);
}

fn run_command(inner: &Rc<RefCell<Inner>>, cmd: Command) {
    match cmd {
        Command::Spawn { worker, init } => {
            if let Err(reason) = spawn(inner, worker) {
                let mut i = inner.borrow_mut();
                let more = i.sup.worker_error(now(), worker, CrashKind::Load, reason);
                i.queue.extend(more);
                return;
            }
            post(inner, worker, &encode(&init));
        }
        Command::Post { worker, msg } => post(inner, worker, &encode(&msg)),
        Command::Terminate { worker } => {
            if let Some(w) = inner.borrow_mut().workers.remove(&worker) {
                w.worker.set_onmessage(None);
                w.worker.set_onerror(None);
                w.worker.terminate();
            }
        }
        Command::Compiled { run, ok, cached } => {
            let cb = inner.borrow_mut().compiled.remove(&run);
            if let Some(mut cb) = cb {
                cb(ok, cached);
                // Put back for a later compile, unless the run has its answer.
                let mut i = inner.borrow_mut();
                if i.done.contains_key(&run) {
                    i.compiled.insert(run, cb);
                }
            }
        }
        Command::ReplacementFailed { reason } => {
            let cb = inner.borrow_mut().on_replacement_failed.take();
            if let Some(mut cb) = cb {
                cb(reason);
                inner.borrow_mut().on_replacement_failed.get_or_insert(cb);
            }
        }
        Command::Finished { run, answer } => {
            let cb = {
                let mut i = inner.borrow_mut();
                i.compiled.remove(&run);
                i.done.remove(&run)
            };
            if let Some(cb) = cb {
                cb(answer);
            }
        }
    }
}

fn spawn(inner: &Rc<RefCell<Inner>>, id: WorkerId) -> Result<(), String> {
    let (url, me) = {
        let i = inner.borrow();
        (i.worker_url.clone(), i.me.clone())
    };
    let worker = web_sys::Worker::new(&url).map_err(|e| format!("the worker did not start: {e:?}"))?;
    let me_msg = me.clone();
    let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
        let Some(inner) = me_msg.upgrade() else { return };
        // The worker posts plain objects; JSON is the protocol's form. A
        // run result's trace, a string of megabytes, is taken out first and
        // passed apart: stringifying it would escape every quote in it only
        // for the decode to unescape them again.
        let data = e.data();
        let key = JsValue::from_str("json");
        let trace = js_sys::Reflect::get(&data, &key).ok().and_then(|v| v.as_string());
        if trace.is_some() {
            let _ = js_sys::Reflect::delete_property(data.unchecked_ref::<js_sys::Object>(), &key);
        }
        let text = js_sys::JSON::stringify(&data).ok().and_then(|s| s.as_string()).unwrap_or_default();
        let cmds = {
            let mut i = inner.borrow_mut();
            match decode_from_worker_with(&text, trace) {
                Ok(msg) => i.sup.message(now(), id, msg),
                Err(DecodeError::Version(v)) => i.sup.worker_error(
                    now(),
                    id,
                    CrashKind::Protocol,
                    format!("the worker speaks protocol {v}"),
                ),
                Err(DecodeError::Invalid(why)) => i.sup.worker_error(now(), id, CrashKind::Protocol, why),
            }
        };
        exec(&inner, cmds);
    });
    // A script that fails to load (a 404, a wrong MIME type) fires a plain
    // `Event`, not an `ErrorEvent`, and has no message.
    let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        e.prevent_default();
        let Some(inner) = me.upgrade() else { return };
        let msg = e
            .dyn_ref::<web_sys::ErrorEvent>()
            .map(web_sys::ErrorEvent::message)
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "the worker script did not load".to_owned());
        let kind = if msg.contains("call stack") || msg.contains("too much recursion") {
            CrashKind::Stack
        } else {
            CrashKind::Load
        };
        let cmds = inner.borrow_mut().sup.worker_error(now(), id, kind, format!("worker error: {msg}"));
        exec(&inner, cmds);
    });
    worker.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    inner
        .borrow_mut()
        .workers
        .insert(id, LiveWorker { worker, _on_message: on_message, _on_error: on_error });
    Ok(())
}

fn post(inner: &Rc<RefCell<Inner>>, worker: WorkerId, json: &str) {
    let i = inner.borrow();
    if let (Some(w), Ok(value)) = (i.workers.get(&worker), js_sys::JSON::parse(json)) {
        // A failed post means the worker is gone; its error event follows.
        let _ = w.worker.post_message(&value);
    }
}

/// Sets the one timer for the supervisor's next wakeup, replacing any.
fn arm_timer(inner: &Rc<RefCell<Inner>>) {
    let (wakeup, me, old) = {
        let mut i = inner.borrow_mut();
        (i.sup.next_wakeup(), i.me.clone(), i.timer.take())
    };
    if let (Some((handle, _closure)), Some(clear)) = (old, global_fn("clearTimeout")) {
        let _ = clear.call1(&JsValue::NULL, &JsValue::from_f64(handle));
    }
    let Some(at) = wakeup else { return };
    let Some(set) = global_fn("setTimeout") else { return };
    let closure = Closure::<dyn FnMut()>::new(move || {
        let Some(inner) = me.upgrade() else { return };
        let cmds = {
            let mut i = inner.borrow_mut();
            i.timer = None;
            i.sup.tick(now())
        };
        exec(&inner, cmds);
    });
    // setTimeout fires at once for a delay above 2^31 - 1 ms; a longer
    // wait just ticks early, which does nothing, and re-arms.
    #[allow(clippy::cast_precision_loss, reason = "a delay in milliseconds, at most 2^31 - 1")]
    let delay = at.saturating_sub(now()).min(0x7fff_ffff) as f64;
    if let Ok(handle) = set.call2(&JsValue::NULL, closure.as_ref(), &JsValue::from_f64(delay)) {
        inner.borrow_mut().timer = Some((handle.as_f64().unwrap_or(0.0), closure));
    }
}

#[cfg(feature = "js-api")]
pub use js::JsClient;

#[cfg(feature = "js-api")]
mod js {
    //! A JavaScript API over [`Client`], for the Playwright tests.

    use super::{Client, Request};
    use crate::protocol::{Engine, RunOptions};
    use crate::supervisor::{Config, Spare, Supersede};
    use serde::Deserialize;
    use wasm_bindgen::prelude::*;

    /// Settings from JavaScript: everything but the engine is optional.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Settings {
        engine: Engine,
        heap: Option<String>,
        stack: Option<String>,
        run_timeout: Option<u64>,
        boot_timeout: Option<u64>,
        cancel_grace: Option<u64>,
        supersede: Option<Supersede>,
        spare: Option<Spare>,
        /// A number, or `false` to never recycle.
        recycle_after: Option<serde_json::Value>,
        /// The same, counting runs.
        recycle_after_runs: Option<serde_json::Value>,
    }

    /// A recycle limit: a number, `false` for none, or unset (`default`).
    fn limit(v: Option<serde_json::Value>, default: Option<u32>) -> Option<u32> {
        match v {
            Some(serde_json::Value::Bool(false)) => None,
            Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).or(default),
            None => default,
        }
    }

    impl Settings {
        fn config(self) -> Config {
            let mut c = Config::new(self.engine);
            if let Some(v) = self.heap {
                c.heap = v;
            }
            if self.stack.is_some() {
                c.stack = self.stack;
            }
            c.run_timeout = self.run_timeout.unwrap_or(c.run_timeout);
            c.boot_timeout = self.boot_timeout.unwrap_or(c.boot_timeout);
            c.cancel_grace = self.cancel_grace.unwrap_or(c.cancel_grace);
            c.supersede = self.supersede.unwrap_or(c.supersede);
            c.spare = self.spare.unwrap_or(c.spare);
            c.recycle_after = limit(self.recycle_after, c.recycle_after);
            c.recycle_after_runs = limit(self.recycle_after_runs, c.recycle_after_runs);
            c
        }
    }

    /// The worker client, for JavaScript. Answers are JSON strings.
    #[wasm_bindgen]
    pub struct JsClient {
        client: Client,
    }

    #[wasm_bindgen]
    impl JsClient {
        /// `settings` is JSON: `{ engine: { id, buildUrl, harnessUrl,
        /// harnessVersion }, heap?, stack?, runTimeout?, bootTimeout?,
        /// cancelGrace?, supersede?: "wait" | "cancel" | "kill", spare?:
        /// "none" | "warm", recycleAfter?: number | false, recycleAfterRuns?:
        /// number | false }`.
        ///
        /// # Errors
        /// When the settings don't parse.
        #[wasm_bindgen(constructor)]
        pub fn new(worker_url: &str, settings: &str) -> Result<JsClient, JsError> {
            let s: Settings = serde_json::from_str(settings)?;
            Ok(JsClient { client: Client::new(worker_url, s.config()) })
        }

        /// Starts a run. `on_compiled(ok, cached)` may be called before
        /// `on_done(answerJson)`, which is called exactly once. Returns the
        /// run's id.
        ///
        /// # Errors
        /// When `options` isn't a JSON object.
        pub fn run(
            &self,
            source: String,
            examples: Vec<String>,
            options: &str,
            on_compiled: js_sys::Function,
            on_done: js_sys::Function,
        ) -> Result<f64, JsError> {
            let options: RunOptions = serde_json::from_str(options)?;
            let id = self.client.run(
                Request { source, examples, options },
                Box::new(move |ok, cached| {
                    let _ = on_compiled.call2(
                        &JsValue::NULL,
                        &JsValue::from_bool(ok),
                        &JsValue::from_bool(cached),
                    );
                }),
                Box::new(move |answer| {
                    let json = serde_json::to_string(&answer).unwrap_or_default();
                    let _ = on_done.call1(&JsValue::NULL, &JsValue::from_str(&json));
                }),
            );
            #[allow(clippy::cast_precision_loss, reason = "run ids stay far below 2^53")]
            Ok(id as f64)
        }

        /// Cancels a run.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "run ids come from run(), whole and positive"
        )]
        pub fn cancel(&self, run: f64) {
            self.client.cancel(run as u64);
        }

        /// `booting`, `idle`, `running` or `broken`.
        #[must_use]
        pub fn status(&self) -> String {
            serde_json::to_string(&self.client.status()).unwrap_or_default().trim_matches('"').to_owned()
        }

        /// How many workers are alive.
        #[must_use]
        pub fn worker_count(&self) -> usize {
            self.client.workers().len()
        }
    }
}
