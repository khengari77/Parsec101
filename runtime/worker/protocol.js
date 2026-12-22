// Protocol v1 between the worker client (main thread) and the runtime worker.
// The reference is docs/runtime-protocol.md; runtime/protocol/fixtures/ holds
// one example of every message, which this file's tests and the Rust types in
// crates/worker-client both read, so the two sides can't drift apart.
//
// Works as a classic worker script (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  const PROTOCOL = 1;

  // What MicroHs's +RTS -H and -K take: a whole number of cells or stack
  // slots, optionally in K or M.
  const HEAP = /^[1-9][0-9]*[KM]?$/;
  const PHASES = ['run', 'compile', 'runtime-error', 'rejected', 'cancelled'];
  const CRASH_KINDS = ['oom', 'stack', 'trap', 'exit', 'load', 'protocol', 'internal'];

  /**
   * @param {unknown} v
   * @returns {v is Record<string, unknown>}
   */
  function isObject(v) { return typeof v === 'object' && v !== null && !Array.isArray(v); }
  /** @param {unknown} v */
  function isRunId(v) { return Number.isSafeInteger(v) && /** @type {number} */ (v) > 0; }
  /** @param {unknown} v */
  function isCount(v) { return Number.isSafeInteger(v) && /** @type {number} */ (v) >= 0; }
  /** @param {unknown} v */
  function isNumber(v) { return typeof v === 'number' && Number.isFinite(v); }
  /** @param {unknown} v */
  function isStrings(v) { return Array.isArray(v) && v.every((x) => typeof x === 'string'); }
  // A line or column: null or absent when MicroHs gives none.
  /** @param {unknown} v */
  function isPosition(v) { return v == null || (Number.isSafeInteger(v) && /** @type {number} */ (v) >= 1); }

  /** @param {unknown} d */
  function isDiagnostics(d) {
    return Array.isArray(d) && d.every((x) => isObject(x) && isPosition(x.line) && isPosition(x.column) && typeof x.message === 'string');
  }

  /** @param {unknown} t */
  function isTimings(t) { return isObject(t) && Object.values(t).every(isNumber); }

  /**
   * Checks a message the main thread sends to the worker. Returns null when
   * it is valid, or what is wrong. An optional field that is null counts as
   * absent, as it does for serde on the Rust side; a run id is at most
   * 2^53 - 1 on both sides. A message whose `protocol` is another
   * number is reported as `version`, so the caller can answer it as a
   * version mismatch instead of a malformed message.
   * @param {unknown} m
   * @returns {null | { error: 'version' | 'invalid', detail: string }}
   */
  function checkToWorker(m) {
    const head = checkHead(m);
    if (head) return head;
    const msg = /** @type {Record<string, unknown>} */ (m);
    switch (msg.type) {
      case 'init': {
        const e = msg.engine;
        if (typeof msg.heap !== 'string' || !HEAP.test(msg.heap)) return bad('init.heap must look like 32M');
        if (msg.stack != null && (typeof msg.stack !== 'string' || !HEAP.test(msg.stack))) return bad('init.stack must look like 4M');
        if (!isObject(e) || typeof e.id !== 'string' || typeof e.buildUrl !== 'string' || typeof e.harnessUrl !== 'string' || !isCount(e.harnessVersion)) {
          return bad('init.engine needs id, buildUrl, harnessUrl and harnessVersion');
        }
        return null;
      }
      case 'run': {
        if (!isRunId(msg.runId)) return bad('run.runId must be a positive integer');
        if (typeof msg.source !== 'string') return bad('run.source must be a string');
        if (!isStrings(msg.examples)) return bad('run.examples must be a list of strings');
        if (msg.options !== undefined) {
          if (!isObject(msg.options)) return bad('run.options must be an object');
          if (msg.options.limit != null && !isCount(msg.options.limit)) return bad('run.options.limit must be a whole number, 0 or more');
          if (msg.options.cap != null && !isCount(msg.options.cap)) return bad('run.options.cap must be a whole number, 0 or more');
          if (msg.options.tokens != null && typeof msg.options.tokens !== 'boolean') return bad('run.options.tokens must be true or false');
        }
        return null;
      }
      case 'cancel':
        return isRunId(msg.runId) ? null : bad('cancel.runId must be a positive integer');
      default:
        return bad('unknown message type ' + JSON.stringify(msg.type));
    }
  }

  /**
   * Checks a message the worker sends to the main thread, as checkToWorker.
   * @param {unknown} m
   * @returns {null | { error: 'version' | 'invalid', detail: string }}
   */
  function checkFromWorker(m) {
    const head = checkHead(m);
    if (head) return head;
    const msg = /** @type {Record<string, unknown>} */ (m);
    switch (msg.type) {
      case 'ready': {
        const e = msg.engine;
        if (!isNumber(msg.bootMs) || /** @type {number} */ (msg.bootMs) < 0) return bad('ready.bootMs must be a number, 0 or more');
        if (!isObject(e) || typeof e.id !== 'string' || !isCount(e.harnessVersion)) return bad('ready.engine needs id and harnessVersion');
        if (typeof msg.heap !== 'string' || !HEAP.test(msg.heap)) return bad('ready.heap must look like 32M');
        if (msg.stack != null && (typeof msg.stack !== 'string' || !HEAP.test(msg.stack))) return bad('ready.stack must look like 4M');
        if (!isCount(msg.memoryBytes)) return bad('ready.memoryBytes must be a whole number');
        return null;
      }
      case 'compiled':
        if (!isRunId(msg.runId)) return bad('compiled.runId must be a positive integer');
        if (msg.cached != null && typeof msg.cached !== 'boolean') return bad('compiled.cached must be true or false');
        return typeof msg.ok === 'boolean' ? null : bad('compiled.ok must be true or false');
      case 'result':
        return checkResult(msg);
      case 'crash':
        if (typeof msg.kind !== 'string' || !CRASH_KINDS.includes(msg.kind)) return bad('crash.kind must be one of ' + CRASH_KINDS.join(', '));
        return typeof msg.reason === 'string' ? null : bad('crash.reason must be a string');
      default:
        return bad('unknown message type ' + JSON.stringify(msg.type));
    }
  }

  /** @param {Record<string, unknown>} msg */
  function checkResult(msg) {
    if (!isRunId(msg.runId)) return bad('result.runId must be a positive integer');
    if (!isTimings(msg.timings)) return bad('result.timings must be an object of numbers');
    switch (msg.phase) {
      case 'run':
        return typeof msg.json === 'string' ? null : bad('a run result needs json, a string');
      case 'compile':
        if (!isDiagnostics(msg.diagnostics)) return bad('a compile result needs diagnostics');
        return isStrings(msg.output) ? null : bad('a compile result needs output, a list of strings');
      case 'runtime-error':
        if (typeof msg.message !== 'string') return bad('a runtime-error result needs message');
        return isStrings(msg.output) ? null : bad('a runtime-error result needs output, a list of strings');
      case 'rejected':
        return isDiagnostics(msg.diagnostics) ? null : bad('a rejected result needs diagnostics');
      case 'cancelled':
        return null;
      default:
        return bad('result.phase must be one of ' + PHASES.join(', '));
    }
  }

  /** @param {unknown} m */
  function checkHead(m) {
    if (!isObject(m)) return bad('a message must be an object');
    if (m.protocol !== PROTOCOL) {
      return isCount(m.protocol)
        ? { error: /** @type {'version'} */ ('version'), detail: 'protocol ' + m.protocol + ', this side speaks ' + PROTOCOL }
        : bad('protocol must be a whole number');
    }
    return null;
  }

  /** @param {string} detail */
  function bad(detail) { return { error: /** @type {'invalid'} */ ('invalid'), detail }; }

  const api = { PROTOCOL, PHASES, CRASH_KINDS, checkToWorker, checkFromWorker };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.P101Protocol = api;
})(typeof self !== 'undefined' ? self : globalThis);
