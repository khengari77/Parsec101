// Web Worker that owns one MicroHs instance (issue #4).
// URL parameters: build=<dir with mhs-embed.js/.wasm>, heap=<cells, e.g. 32M>.
// Messages in:  { type: 'run', runId, source, harness?, examples }
// Messages out: { type: 'ready', bootMs }
//               { type: 'compiled', runId, ok }   (compiling ended; only when the module was recompiled)
//               { type: 'result', runId, phase, json | diagnostics | output, timings }
//               { type: 'crash', reason }   (the runtime exited or aborted)
importScripts('mhs-session.js');

const params = new URL(self.location.href).searchParams;
const build = params.get('build') || '../build/parsec/';
const heap = params.get('heap') || '32M';
const session = new MhsSession();
const t0 = performance.now();
let crashed = false;
function crash(reason) {
  if (crashed) return;
  crashed = true;
  postMessage({ type: 'crash', reason: String(reason) });
}

self.Module = Object.assign({
  arguments: ['+RTS', '-H' + heap, '-RTS'],
  locateFile: (f) => build + f,
  onExit: (code) => crash('exit ' + code),
  onAbort: (what) => crash('abort ' + what),
}, session.moduleOptions());
// The RTS reports fatal errors (heap exhausted, stack overflow) on stderr
// as "ERR: ..." and then exits.
const printErr = self.Module.printErr;
self.Module.printErr = (s) => { printErr(s); if (/^ERR\b/.test(s)) crash(s); };
importScripts(build + 'mhs-embed.js');
session.attach(self.Module);
session.ready().then(() => postMessage({ type: 'ready', bootMs: performance.now() - t0 }));

let chain = Promise.resolve();
self.onmessage = (e) => {
  const m = e.data;
  if (m.type !== 'run') return;
  chain = chain.then(async () => {
    const r = await session.run(m, (ok) => postMessage({ type: 'compiled', runId: m.runId, ok }));
    postMessage(Object.assign({ type: 'result', runId: m.runId }, r));
  });
};
