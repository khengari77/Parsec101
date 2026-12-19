// Web Worker that owns one MicroHs instance (issue #4).
// URL parameters: build=<dir with mhs-embed.js/.wasm>, heap=<cells, e.g. 32M>.
// Messages in:  { type: 'run', runId, source, harness?, examples }
// Messages out: { type: 'ready', bootMs }
//               { type: 'compiled', runId, ok }   (compiling ended; only when the module was recompiled)
//               { type: 'result', runId, phase, json | diagnostics | output, timings }
//               { type: 'crash', reason }   (the runtime exited or aborted)
importScripts('mhs-session.js');
/** @type {any} */
const g = self; // classic worker: the scripts share this global scope

const params = new URL(self.location.href).searchParams;
const build = params.get('build') || '../build/parsec/';
const heap = params.get('heap') || '32M';
const session = new g.MhsSession();
const t0 = performance.now();
let crashed = false;
function crash(reason) {
  if (crashed) return;
  crashed = true;
  postMessage({ type: 'crash', reason: String(reason) });
}

g.Module = Object.assign({
  arguments: ['+RTS', '-H' + heap, '-RTS'],
  locateFile: (f) => build + f,
  onExit: (code) => crash('exit ' + code),
  onAbort: (what) => crash('abort ' + what),
}, session.moduleOptions());
// The RTS reports fatal errors on stderr and then calls exit(), which
// onExit also catches. Match only the exact lines of MicroHs's runtime
// (src/runtime/eval.c at the pinned commit) that a user's parser can cause,
// so a parser that writes "ERR ..." to stderr (Debug.Trace) doesn't kill
// the worker. FATAL is an internal error: any FATAL line is a crash.
const FATAL_LINE = new RegExp('^(?:FATAL: .*|ERR: (?:' + [
  'Out of memory', 'stack overflow', 'heap exhausted', 'deadlock', 'alloc_node',
  'ARR_ALLOC', 'recursive rnf\\(\\)', 'exception while trying to die', 'mhs error: .*',
].join('|') + '))$');
const printErr = g.Module.printErr;
g.Module.printErr = (s) => { printErr(s); if (FATAL_LINE.test(s)) crash(s); };
importScripts(build + 'mhs-embed.js');
session.attach(g.Module);
session.ready().then(() => postMessage({ type: 'ready', bootMs: performance.now() - t0 }));

let chain = Promise.resolve();
self.onmessage = (e) => {
  const m = e.data;
  if (m.type !== 'run') return;
  // A run that throws leaves the session in an unknown state: report a crash,
  // so the client replaces this worker, and keep the chain from rejecting
  // (a rejected chain would drop every later run without a reply).
  chain = chain.then(async () => {
    const r = await session.run(m, (ok) => postMessage({ type: 'compiled', runId: m.runId, ok }));
    postMessage(Object.assign({ type: 'result', runId: m.runId }, r));
  }).catch((err) => crash('worker: ' + (err instanceof Error ? err.message : String(err))));
};
