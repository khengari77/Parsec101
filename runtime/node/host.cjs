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
const { lineKind, errorKind } = require('../worker/crash.js');

const DEFAULT_HARNESS = path.join(__dirname, '..', '..', 'spike', 'hs', 'Harness.hs');

// The modules emscripten's Node glue may load. Not node:child_process: the
// glue's system() runs a shell with it, and MicroHs calls system() for the
// C preprocessor, so a module with {-# LANGUAGE CPP #-} that got past the
// guard would run a program on the machine running the tests.
const GLUE_MODULES = new Set(['node:fs', 'node:crypto']);

/** @param {string} name */
function glueRequire(name) {
  if (GLUE_MODULES.has(name)) return require(name);
  throw new Error('the test host does not give the MicroHs runtime ' + name);
}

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
  g.require = glueRequire;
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
    const kind = lineKind(s);
    if (kind) onCrash({ kind, reason: s });
  };
  // A recursion that is deep in C (Integer arithmetic under foldr) exhausts
  // V8's own stack and comes out of the runtime as an uncaught RangeError.
  process.on('uncaughtException', (e) => {
    onCrash({ kind: errorKind(e), reason: e && e.name + ': ' + e.message });
  });
  vm.runInThisContext(fs.readFileSync(g.__filename, 'utf8'), { filename: 'mhs-embed.js' });
  driver.attach(g.Module);
  await driver.ready();
  const runtime = new Runtime({ driver, engine: engineV1, harness: fs.readFileSync(harness, 'utf8'), guard, compileVerdict });
  const memoryBytes = g.wasmMemory ? g.wasmMemory.buffer.byteLength : 0;
  return { runtime, driver, bootMs: performance.now() - t0, memoryBytes, crash };
}

module.exports = { boot, glueRequire, DEFAULT_HARNESS };
