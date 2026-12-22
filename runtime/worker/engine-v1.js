// The engine adapter for harness I/O version 1 (docs/runtime-protocol.md):
// which files a run writes into MEMFS, and how its output becomes a result.
// The harness is Text.Parsec.Trace.Run (parsec-traced) and prints the trace,
// version 1; nothing else in the runtime knows what the harness prints.
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  const VERSION = 1;
  const EXCEPTION = '*** Exception: ';

  /**
   * The files one run writes, apart from UserParser.hs and Harness.hs.
   * @param {{ examples: string[], options?: { limit?: number | null, cap?: number | null, tokens?: boolean | null } }} req
   * @param {string} nonce
   * @returns {Record<string, string>}
   */
  function files(req, nonce) {
    const o = req.options ?? {};
    /** @type {Record<string, string>} */
    const out = { 'ex/n': String(req.examples.length), 'ex/limit': String(o.limit ?? 200), 'ex/nonce': nonce };
    // Always written, since MEMFS keeps the last run's files: an empty file
    // is the harness's own default (a cap of 2000, no token events).
    out['ex/cap'] = o.cap == null ? '' : String(o.cap);
    out['ex/tokens'] = o.tokens == null ? '' : (o.tokens ? '1' : '0');
    req.examples.forEach((e, i) => { out['ex/' + i] = e; });
    return out;
  }

  /**
   * The harness prints @@BEGIN<nonce>@@<json>@@END<nonce>@@ on one line and
   * escapes every '@' inside the JSON, so neither the JSON nor anything the
   * parser prints itself (Debug.Trace) can contain this run's markers. The
   * harness empties ex/nonce before the parser runs (files() writes it again
   * for every run), and the nonce is never typed into the REPL, whose
   * history file a parser could read (runtime.js, harnessMain), so a parser
   * that gets IO past the guard can't print the markers itself. It can still
   * print into the line between two examples, which the harness prints one
   * at a time, inside the genuine markers. So the document must have one row
   * per test string, in order, each with the test string as its input: an
   * added or replaced row is refused. (A real row folded into a field of
   * another is a type or a duplicate field, which the UI's decode refuses.)
   * The guard is what keeps IO out; this only limits what a way past it
   * could print.
   *
   * The result is the last line that ends with the end marker, from its last
   * begin marker. A line with the begin marker and no end marker is a run
   * the harness didn't finish. A parser that throws doesn't cause one: its
   * example gets status exception and the harness goes on. Only an
   * interrupt or a crash stops the harness midway, and neither gets here:
   * a cancel is answered before this is called, and a crash (a stack
   * overflow too) ends the worker. Such a line is still a runtime error,
   * never a partial result.
   * @param {string[]} lines what `Harness.main` printed
   * @param {string} nonce
   * @param {string[]} inputs the test strings, as written to ex/
   * @returns {{ phase: 'run', json: string } | { phase: 'runtime-error', message: string, output: string[] }}
   */
  function result(lines, nonce, inputs) {
    const BEGIN = '@@BEGIN' + nonce + '@@', END = '@@END' + nonce + '@@';
    for (let i = lines.length - 1; i >= 0; i--) {
      const line = lines[i];
      const start = line.lastIndexOf(BEGIN);
      if (start >= 0 && line.endsWith(END) && start + BEGIN.length <= line.length - END.length) {
        const json = line.slice(start + BEGIN.length, line.length - END.length);
        /** @type {any} */
        let doc;
        try { doc = JSON.parse(json); } catch { return runtimeError(lines, 'the harness printed text that is not JSON'); }
        if (doc === null || typeof doc !== 'object' || doc.version !== VERSION) {
          return runtimeError(lines, 'the harness printed JSON of another version');
        }
        const rows = doc.examples;
        if (!Array.isArray(rows) || rows.length !== inputs.length
          || !rows.every((e, k) => e !== null && typeof e === 'object' && e.input === inputs[k])) {
          return runtimeError(lines, 'the harness printed rows that are not the test strings');
        }
        return { phase: 'run', json };
      }
    }
    return runtimeError(lines, 'the harness printed no result');
  }

  // The message of the last exception the run printed, or the fallback.
  // The last: the REPL reports the exception after anything the user's code
  // printed, and that could look like an exception too (Debug.Trace).
  /**
   * @param {string[]} lines
   * @param {string} fallback
   */
  function runtimeError(lines, fallback) {
    let message = fallback;
    for (const line of lines) {
      const at = line.indexOf(EXCEPTION);
      if (at >= 0) message = line.slice(at + EXCEPTION.length);
    }
    return { phase: /** @type {'runtime-error'} */ ('runtime-error'), message, output: lines };
  }

  const api = { VERSION, files, result };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.P101EngineV1 = api;
})(typeof self !== 'undefined' ? self : globalThis);
