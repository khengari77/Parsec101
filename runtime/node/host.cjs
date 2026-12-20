// Boots the MicroHs web build in Node (the same V8 as Chrome) with the same
// runtime code the worker uses (runtime/worker/), for the real-wasm tests and
// the QuickCheck oracle. Only one instance per Node process: emscripten's
// loader keeps its state in globals.
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const { ReplDriver } = require('../worker/repl-driver.js');
const { Runtime } = require('../worker/runtime.js');
const guard = require('../worker/guard.js');
const { compileVerdict } = require('../worker/diagnostics.js');
const engineV1 = require('../worker/engine-v1.js');

const DEFAULT_HARNESS = path.join(__dirname, '..', '..', 'spike', 'hs', 'Harness.hs');

/**
 * @param {{ build: string, heap?: string, stack?: string, harness?: string }} opts
 * @returns {Promise<{ runtime: any, driver: any, bootMs: number, memoryBytes: number, crash: Promise<{ kind: string, reason: string }> }>}
 */
async function boot({ build, heap = '32M', stack, harness = DEFAULT_HARNESS }) {
  const buildDir = path.resolve(build);
  const t0 = performance.now();
  const driver = new ReplDriver();
  /** @type {(c: { kind: string, reason: string }) => void} */
  let onCrash = () => {};
  const crash = new Promise((resolve) => { onCrash = resolve; });
  /** @type {any} */
  const g = globalThis;
  g.require = require;
  g.__dirname = buildDir;
  g.__filename = path.join(buildDir, 'mhs-embed.js');
  g.Module = Object.assign({
    arguments: ['+RTS', '-H' + heap, ...(stack ? ['-K' + stack] : []), '-RTS'],
    locateFile: (/** @type {string} */ f) => path.join(buildDir, f),
    onExit: (/** @type {number} */ code) => onCrash({ kind: 'exit', reason: 'exit ' + code }),
    onAbort: (/** @type {unknown} */ what) => onCrash({ kind: 'trap', reason: 'abort ' + String(what) }),
    // emscripten's Node path calls process.exit when the runtime exits
    // unless told not to; the tests want to see the crash instead.
    noExitRuntime: true,
  }, driver.moduleOptions());
  const printErr = g.Module.printErr;
  g.Module.printErr = (/** @type {string} */ s) => {
    printErr(s);
    if (/^ERR: (?:Out of memory|heap exhausted)/.test(s)) onCrash({ kind: 'oom', reason: s });
    else if (/^ERR: stack overflow/.test(s)) onCrash({ kind: 'stack', reason: s });
    else if (/^\S+: uncaught exception: /.test(s)) onCrash({ kind: 'exit', reason: s });
  };
  // A recursion that is deep in C (Integer arithmetic under foldr) exhausts
  // V8's own stack and comes out of the runtime as an uncaught RangeError.
  process.on('uncaughtException', (e) => {
    const text = e && e.name + ': ' + e.message;
    onCrash({ kind: /Maximum call stack size exceeded/.test(text) ? 'stack' : /RuntimeError/.test(text) ? 'trap' : 'internal', reason: text });
  });
  vm.runInThisContext(fs.readFileSync(g.__filename, 'utf8'), { filename: 'mhs-embed.js' });
  driver.attach(g.Module);
  await driver.ready();
  const runtime = new Runtime({ driver, engine: engineV1, harness: fs.readFileSync(harness, 'utf8'), guard, compileVerdict });
  const memoryBytes = g.wasmMemory ? g.wasmMemory.buffer.byteLength : 0;
  return { runtime, driver, bootMs: performance.now() - t0, memoryBytes, crash };
}

module.exports = { boot, DEFAULT_HARNESS };
