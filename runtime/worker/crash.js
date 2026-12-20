// What a crash of the MicroHs runtime is, from a line it printed on stderr
// or from a JavaScript error out of it. Shared by worker.js and
// runtime/node/host.cjs, so the browser and the Node tests classify alike.
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  // MicroHs's runtime reports fatal errors on stderr and then exits. Match
  // only the exact lines of its runtime (src/runtime/eval.c at the pinned
  // commit) that a user's parser can cause, so a parser that writes "ERR ..."
  // itself (Debug.Trace) doesn't kill the worker. FATAL is an internal error.
  // "<program>: uncaught exception: ..." means the REPL itself died, which an
  // interrupt that misses the user's code can cause (runtime.js, harnessMain).
  // Debug.Trace writes to stderr too, so a parser that prints one of these
  // exact lines is taken for a crash: the worker is replaced, and the next
  // run works.
  const FATAL_LINE = new RegExp('^(?:FATAL: .*|ERR: (?:' + [
    'Out of memory', 'stack overflow', 'heap exhausted', 'deadlock', 'alloc_node',
    'ARR_ALLOC', 'recursive rnf\\(\\)', 'exception while trying to die', 'mhs error: .*',
  ].join('|') + '))$|^\\S+: uncaught exception: ');

  /**
   * The crash kind of a stderr line, or null when it isn't fatal.
   * @param {string} line
   * @returns {'oom' | 'stack' | 'exit' | null}
   */
  function lineKind(line) {
    if (!FATAL_LINE.test(line)) return null;
    if (/^ERR: (?:Out of memory|heap exhausted|alloc_node|ARR_ALLOC)/.test(line)) return 'oom';
    if (/^ERR: stack overflow/.test(line)) return 'stack';
    return 'exit';
  }

  // What a JavaScript error out of the runtime means. A recursion that is
  // deep in C (Integer arithmetic under foldr) exhausts the engine's own
  // stack before MicroHs's evaluation stack, and surfaces as a RangeError;
  // either way the runtime's state is gone.
  /**
   * @param {unknown} err
   * @returns {'stack' | 'trap' | 'internal'}
   */
  function errorKind(err) {
    const text = err instanceof Error ? err.name + ': ' + err.message : String(err);
    if (/Maximum call stack size exceeded|too much recursion/i.test(text)) return 'stack';
    if (/RuntimeError|unreachable|Aborted/.test(text)) return 'trap';
    return 'internal';
  }

  const api = { lineKind, errorKind };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.P101Crash = api;
})(typeof self !== 'undefined' ? self : globalThis);
