// The runtime worker: owns one MicroHs instance and speaks protocol v1
// (docs/runtime-protocol.md) with the worker client on the main thread.
//
// It waits for `init` before loading MicroHs, so the heap and the engine are
// settings rather than URL parameters. Runs are answered one at a time, in
// order. A crash is reported once, and then the worker answers nothing more:
// the client terminates and replaces it.
importScripts('protocol.js', 'crash.js', 'repl-driver.js', 'diagnostics.js', 'guard.js', 'engine-v1.js', 'runtime.js');
/** @type {any} */
const g = self; // classic worker: the scripts share this global scope
const P = g.P101Protocol;

/** @type {Record<number, any>} */
const ENGINES = { 1: g.P101EngineV1 };

let crashed = false;
let initialised = false;
/** @type {any} */
let runtime = null;
// Resolves when MicroHs is ready, so runs sent early wait for it.
/** @type {(v?: unknown) => void} */
let bootDone = () => {};
const booted = new Promise((resolve) => { bootDone = resolve; });
/** @type {Promise<unknown>} */
let chain = booted;
// Cancels for runs that haven't started yet. Run ids only grow, so a cancel
// for an id at or below the last run started is for a run that is over, and
// each run start drops the cancels below its id.
/** @type {Set<number>} */
const cancelledEarly = new Set();
let lastStarted = 0;

/** @param {Record<string, unknown>} msg */
function send(msg) { if (!crashed) postMessage(Object.assign({ protocol: P.PROTOCOL }, msg)); }

/**
 * @param {string} kind
 * @param {unknown} reason
 */
function crash(kind, reason) {
  if (crashed) return;
  send({ type: 'crash', kind, reason: String(reason) });
  crashed = true;
}

const C = g.P101Crash;

self.addEventListener('error', (e) => {
  e.preventDefault();
  crash(C.errorKind(e.error ?? e.message), e.message || String(e.error));
});
self.addEventListener('unhandledrejection', (e) => {
  e.preventDefault();
  crash(C.errorKind(e.reason), String(e.reason));
});

/** @param {any} init */
async function boot(init) {
  const t0 = performance.now();
  const engine = ENGINES[init.engine.harnessVersion];
  if (!engine) { crash('load', 'no engine adapter for harness version ' + init.engine.harnessVersion); return; }
  let harness;
  try {
    const r = await fetch(init.engine.harnessUrl);
    if (!r.ok) throw new Error('HTTP ' + r.status);
    harness = await r.text();
  } catch (e) {
    crash('load', 'the harness did not load: ' + (e instanceof Error ? e.message : String(e)));
    return;
  }
  const driver = new g.ReplDriver();
  const buildUrl = new URL(init.engine.buildUrl, self.location.href).href;
  g.Module = Object.assign({
    arguments: ['+RTS', '-H' + init.heap, ...(init.stack ? ['-K' + init.stack] : []), '-RTS'],
    /** @param {string} f */
    locateFile: (f) => buildUrl + f,
    /** @param {number} code */
    onExit: (code) => crash('exit', 'exit ' + code),
    /** @param {unknown} what */
    onAbort: (what) => crash('trap', 'abort ' + String(what)),
  }, driver.moduleOptions());
  const printErr = g.Module.printErr;
  /** @param {string} s */
  g.Module.printErr = (s) => { printErr(s); const kind = C.lineKind(s); if (kind) crash(kind, s); };
  try {
    importScripts(buildUrl + 'mhs-embed.js');
  } catch (e) {
    crash('load', 'MicroHs did not load: ' + (e instanceof Error ? e.message : String(e)));
    return;
  }
  driver.attach(g.Module);
  await driver.ready();
  runtime = new g.P101Runtime({ driver, engine, harness, guard: g.P101Guard, compileVerdict: g.P101Diagnostics.compileVerdict });
  const memory = g.wasmMemory && g.wasmMemory.buffer ? g.wasmMemory.buffer.byteLength : 0;
  send({
    type: 'ready',
    bootMs: performance.now() - t0,
    engine: { id: init.engine.id, harnessVersion: init.engine.harnessVersion },
    heap: init.heap,
    ...(init.stack ? { stack: init.stack } : {}),
    memoryBytes: memory,
  });
  bootDone();
}

self.onmessage = (e) => {
  const m = e.data;
  const bad = P.checkToWorker(m);
  // A message this worker can't read is a bug or a stale bundle on the other
  // side; answering it with a crash makes the client replace this worker
  // instead of waiting for an answer that never comes.
  if (bad) { crash('protocol', bad.detail); return; }
  if (crashed) return;
  switch (m.type) {
    case 'init':
      if (initialised) return;
      initialised = true;
      boot(m).catch((err) => crash('internal', 'boot: ' + (err instanceof Error ? err.message : String(err))));
      break;
    case 'run':
      // One run at a time, in order. A throw from the runtime leaves the
      // REPL in an unknown state: report a crash so the client replaces
      // this worker, and keep the chain from rejecting (a rejected chain
      // would drop every later run without an answer).
      chain = chain.then(async () => {
        if (crashed) return;
        lastStarted = Math.max(lastStarted, m.runId);
        for (const id of cancelledEarly) if (id < m.runId) cancelledEarly.delete(id);
        if (cancelledEarly.delete(m.runId)) { send({ type: 'result', runId: m.runId, phase: 'cancelled', timings: { total: 0 } }); return; }
        const r = await runtime.run(m, (/** @type {boolean} */ ok, /** @type {boolean | undefined} */ cached) => send(cached ? { type: 'compiled', runId: m.runId, ok, cached } : { type: 'compiled', runId: m.runId, ok }));
        send(Object.assign({ type: 'result', runId: m.runId }, r));
      }).catch((err) => crash('internal', 'worker: ' + (err instanceof Error ? err.message : String(err))));
      break;
    case 'cancel':
      if ((!runtime || !runtime.cancel(m.runId)) && m.runId > lastStarted) cancelledEarly.add(m.runId);
      break;
    default:
      break;
  }
};
