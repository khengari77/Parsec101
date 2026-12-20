// The runtime worker: owns one MicroHs instance and speaks protocol v1
// (docs/runtime-protocol.md) with the worker client on the main thread.
//
// It waits for `init` before loading MicroHs, so the heap and the engine are
// settings rather than URL parameters. Runs are answered one at a time, in
// order. A crash is reported once, and then the worker answers nothing more:
// the client terminates and replaces it.
importScripts('protocol.js', 'repl-driver.js', 'diagnostics.js', 'guard.js', 'engine-v0.js', 'runtime.js');
/** @type {any} */
const g = self; // classic worker: the scripts share this global scope
const P = g.P101Protocol;

/** @type {Record<number, any>} */
const ENGINES = { 0: g.P101EngineV0 };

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
// Cancels for runs that haven't started yet.
const cancelledEarly = new Set();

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

// MicroHs's runtime reports fatal errors on stderr and then exits. Match
// only the exact lines of its runtime (src/runtime/eval.c at the pinned
// commit) that a user's parser can cause, so a parser that writes "ERR ..."
// itself (Debug.Trace) doesn't kill the worker. FATAL is an internal error.
// "<program>: uncaught exception: ..." means the REPL itself died, which an
// interrupt that misses the user's code can cause (runtime.js, harnessMain).
const FATAL_LINE = new RegExp('^(?:FATAL: .*|ERR: (?:' + [
  'Out of memory', 'stack overflow', 'heap exhausted', 'deadlock', 'alloc_node',
  'ARR_ALLOC', 'recursive rnf\\(\\)', 'exception while trying to die', 'mhs error: .*',
].join('|') + '))$|^\\S+: uncaught exception: ');
/** @param {string} line */
function crashKind(line) {
  if (/^ERR: (?:Out of memory|heap exhausted|alloc_node|ARR_ALLOC)/.test(line)) return 'oom';
  if (/^ERR: stack overflow/.test(line)) return 'stack';
  return 'exit';
}

// What a JavaScript error out of the runtime means. A recursion that is deep
// in C (Integer arithmetic under foldr) exhausts the engine's own stack
// before MicroHs's evaluation stack, and surfaces as a RangeError; either
// way the runtime's state is gone.
/** @param {unknown} err */
function errorKind(err) {
  const text = err instanceof Error ? err.name + ': ' + err.message : String(err);
  if (/Maximum call stack size exceeded|too much recursion/i.test(text)) return 'stack';
  if (/RuntimeError|unreachable|Aborted/.test(text)) return 'trap';
  return 'internal';
}
self.addEventListener('error', (e) => {
  e.preventDefault();
  crash(errorKind(e.error ?? e.message), e.message || String(e.error));
});
self.addEventListener('unhandledrejection', (e) => {
  e.preventDefault();
  crash(errorKind(e.reason), String(e.reason));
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
  g.Module.printErr = (s) => { printErr(s); if (FATAL_LINE.test(s)) crash(crashKind(s), s); };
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
        if (cancelledEarly.delete(m.runId)) { send({ type: 'result', runId: m.runId, phase: 'cancelled', timings: { total: 0 } }); return; }
        const r = await runtime.run(m, (/** @type {boolean} */ ok) => send({ type: 'compiled', runId: m.runId, ok }));
        send(Object.assign({ type: 'result', runId: m.runId }, r));
      }).catch((err) => crash('internal', 'worker: ' + (err instanceof Error ? err.message : String(err))));
      break;
    case 'cancel':
      if (!runtime || !runtime.cancel(m.runId)) cancelledEarly.add(m.runId);
      break;
    default:
      break;
  }
};
