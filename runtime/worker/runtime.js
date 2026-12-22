// One MicroHs instance's runs: the guard, writing the files, compiling when
// the source changed, running the harness, cancelling. Used by worker.js in
// the browser and by runtime/node/host.cjs in Node (tests, QuickCheck
// oracle), so both run exactly the same code.
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  /**
   * @typedef {{ runId: number, source: string, examples: string[], options?: Record<string, unknown> & { limit?: number } }} RunRequest
   * @typedef {{ line: number | null, column: number | null, message: string }} Diagnostic
   * @typedef {{ phase: 'run', json: string }
   *   | { phase: 'compile', diagnostics: Diagnostic[], output: string[] }
   *   | { phase: 'runtime-error', message: string, output: string[] }
   *   | { phase: 'rejected', diagnostics: Diagnostic[] }
   *   | { phase: 'cancelled' }} Outcome
   * @typedef {Outcome & { timings: Record<string, number> }} RunResult
   * @typedef {{ files: (req: RunRequest, nonce: string) => Record<string, string>,
   *   result: (lines: string[], nonce: string) => Outcome }} Engine
   * @typedef {{ runId: number, cancelled: boolean, interruptNow: () => void }} RunState
   */

  // A fresh nonce for the harness markers: 16 hex digits, no '@'.
  function newNonce() {
    const b = new Uint8Array(8);
    globalThis.crypto.getRandomValues(b);
    return Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  }

  // The text with each lone surrogate replaced by U+FFFD. Emscripten writes
  // one as bytes that aren't UTF-8, and MicroHs then fails the whole run
  // reading the file ("hGetContents: surrogate"). One UTF-16 unit stays one,
  // so the guard's and the editor's columns don't move.
  /** @param {string} s */
  const wellFormed = (s) => s.replace(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/g, '\uFFFD');

  class Runtime {
    /**
     * @param {{ driver: any, engine: Engine, harness: string,
     *   guard: { check: (s: string) => Diagnostic[] },
     *   compileVerdict: (out: string[]) => { ok: boolean, diagnostics: Diagnostic[] } }} parts
     */
    constructor({ driver, engine, harness, guard, compileVerdict }) {
      this.driver = driver;
      this.engine = engine;
      this.harness = harness;
      this.guard = guard;
      this.compileVerdict = compileVerdict;
      // The source of the last module that compiled, while the REPL still
      // holds it compiled; null when the next run must import again.
      /** @type {string | null} */
      this.compiledSource = null;
      /** @type {RunState | null} */
      this.current = null;
      // The files the last run wrote. MEMFS keeps a file until it is
      // removed, so a run with fewer test strings than an earlier one would
      // leave the extra ex/<i> files, and their bytes, in memory.
      /** @type {Set<string>} */
      this.written = new Set();
    }

    /**
     * Runs one request. onCompiled(ok) is called as soon as compiling ends,
     * when this run compiles; onCompiled(true, true) when the module was
     * already compiled and the import is skipped. Never throws for anything the user's code
     * does; a throw means the runtime itself is broken.
     * @param {RunRequest} req
     * @param {(ok: boolean, cached?: boolean) => void} [onCompiled]
     * @returns {Promise<RunResult>}
     */
    async run(req, onCompiled) {
      const now = () => performance.now();
      const t0 = now();
      /** @type {RunState} */
      const run = { runId: req.runId, cancelled: false, interruptNow: () => {} };
      this.current = run;
      try {
        /** @type {Record<string, number>} */
        const timings = {};
        const done = (/** @type {Outcome} */ o) => Object.assign(o, { timings: Object.assign(timings, { total: now() - t0 }) });

        const refused = this.guard.check(req.source);
        if (refused.length) return done({ phase: 'rejected', diagnostics: refused });

        const nonce = newNonce();
        /** @type {Record<string, string>} */
        // Harness.hs is written again each run: the user's code runs with
        // IO if it gets past the guard, and could have overwritten it. The
        // same bytes don't make the REPL recompile (it checks by MD5).
        const files = Object.assign({ 'UserParser.hs': req.source, 'Harness.hs': this.harness, 'ex/cancel': '0' }, this.engine.files(req, nonce));
        for (const k of Object.keys(files)) files[k] = wellFormed(files[k]);
        this.driver.writeFiles(files);
        this.driver.removeFiles([...this.written].filter((k) => !(k in files)));
        this.written = new Set(Object.keys(files));
        const t1 = now();
        timings.write = t1 - t0;

        // Importing the same line again makes the REPL revalidate its cache
        // by MD5 and recompile only what changed. It also makes the REPL
        // rebuild its type-checking state for the next expression, which
        // costs about as much as compiling the module, so when only the
        // examples changed it is skipped.
        if (this.compiledSource !== req.source) {
          this.compiledSource = null;
          const out = await this.driver.command('import Harness');
          timings.compile = now() - t1;
          // Said even when a cancel came during the import: the import ran
          // to its end, and the client counts compiles to recycle a REPL
          // that grows with each one.
          const verdict = this.compileVerdict(out);
          if (onCompiled) onCompiled(verdict.ok);
          // A failed compile is the answer even under a cancel: the client
          // has heard compiled(false) and won't ask for this module again.
          if (!verdict.ok) return done({ phase: 'compile', diagnostics: verdict.diagnostics, output: out });
          this.compiledSource = req.source;
          if (run.cancelled) return done(await this.cancelled(run));
        } else if (onCompiled) {
          // Said here too, so the client always knows when the harness
          // starts: it may not know the module was kept (after a cancel
          // whose answer came late, or a timeout that kept the worker).
          onCompiled(true, true);
        }
        if (run.cancelled) return done(await this.cancelled(run));
        const t2 = now();
        const out = await this.harnessMain(run, nonce);
        timings.run = now() - t2;
        if (run.cancelled) return done(await this.cancelled(run));
        return done(this.engine.result(out, nonce));
      } finally {
        if (this.current === run) this.current = null;
      }
    }

    // Runs the harness, and makes a cancel interrupt only the user's code.
    //
    // Ctrl-C sets a flag that MicroHs checks every so often while it
    // evaluates (about every 32 ms), and then throws UserInterrupt wherever
    // it is. The REPL catches exceptions only around evaluating an
    // expression (src/MicroHs/Interactive.hs, evalExpr), not while it
    // imports, compiles or reads a line, and an interrupt that lands there
    // ends the REPL ("uncaught exception: user interrupt"). So:
    //  - the command prints a line from inside the evaluation before it
    //    calls Harness.main, and Ctrl-C is sent only between that line and
    //    the harness's result, once;
    //  - an interrupt sent just before the harness finishes can still be
    //    pending when it returns, so the command ends with a wait, still
    //    inside the evaluation, that loops while ex/cancel says "1" until
    //    the pending interrupt ends it. The cancel writes "1" before it
    //    sends Ctrl-C; JavaScript and the wasm share one thread, so the wait
    //    sees "1" only if Ctrl-C has been sent and wasn't used up yet.
    // A cancel that comes before the harness starts waits for that line. The
    // compile before it is usually short, but it can loop (MicroHs's
    // instance resolution has no depth limit): then only terminating the
    // worker stops it, which the client does after the cancel's grace.
    //
    // Only stdout lines switch user mode on or off. The user's code writes
    // to stderr (Debug.Trace), and the harness prints its result as one
    // stdout line, so the next stdout line after the RUN line is either the
    // result, ending with END, or the REPL's report of an exception (joined
    // to the harness's half-printed line when the parser threw mid-way).
    /**
     * @param {RunState} run
     * @param {string} nonce
     */
    async harnessMain(run, nonce) {
      // The RUN line is typed into the REPL, which saves every line it reads
      // to ~/.mhsi, so it gets a token of its own: the nonce is never typed
      // (#32). END is only printed, by the harness.
      const RUN = '@@RUN' + newNonce() + '@@', END = '@@END' + nonce + '@@';
      let inUserCode = false;
      const fire = () => {
        inUserCode = false;
        this.driver.writeFiles({ 'ex/cancel': '1' });
        this.driver.interrupt();
      };
      run.interruptNow = () => { if (inUserCode) fire(); };
      this.driver.lineHook = (/** @type {string} */ l, /** @type {boolean} */ err) => {
        if (err) return;
        if (l === RUN) { inUserCode = true; if (run.cancelled) fire(); }
        else if (l.endsWith(END) || l.includes('*** Exception: ')) inUserCode = false;
      };
      try {
        const wait = 'let { w = readFile "ex/cancel" >>= \\c -> if c == "1" then w else return () } in w';
        const out = await this.driver.command('putStrLn "' + RUN + '" >> Harness.main >> (' + wait + ')');
        return out.filter((l) => l !== RUN);
      } finally {
        this.driver.lineHook = null;
        run.interruptNow = () => {};
      }
    }

    // A cancel leaves the compiled module as it was: Ctrl-C goes only to the
    // harness, never to the import (see interruptNow), so an interrupted
    // run can't leave half an import behind, and the next run with the
    // same module skips the import.
    /** @param {RunState} run */
    async cancelled(run) {
      run.interruptNow = () => {};
      return /** @type {Outcome} */ ({ phase: 'cancelled' });
    }

    /**
     * Stops the run if it is the one in flight. Returns whether it was.
     * @param {number} runId
     */
    cancel(runId) {
      const run = this.current;
      if (!run || run.runId !== runId || run.cancelled) return false;
      run.cancelled = true;
      run.interruptNow();
      return true;
    }
  }

  if (typeof module !== 'undefined' && module.exports) module.exports = { Runtime };
  else root.P101Runtime = Runtime;
})(typeof self !== 'undefined' ? self : globalThis);
