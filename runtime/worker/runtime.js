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

  // The serve loop: `Serve.serve Harness.main "<token>"` runs Harness.main
  // once for each request line, all inside one REPL evaluation, so a run
  // whose module is already compiled pays no compile: the REPL compiles
  // every line it is given, which costs 1 to 3 s, far more than most runs
  // take. It belongs to the runtime, not the engine: it only needs an
  // action to run, and GHC (ci/golden.sh) can't link GETRAW. It doesn't
  // import Harness, so the REPL compiles it once, not again on every edit
  // of the user's module (that cost each import about 500 ms).
  //
  // It prints @@READY<token>@@, then reads lines from the REPL's input
  // (Haskell's stdin is at its end in the web build; GETRAW reads the bytes
  // _set_input_char gives, one per call). `r<tok>` runs the harness between
  // @@RUN<tok>@@ and @@DONE<tok>@@; a line starting with ':' is skipped (the
  // driver's marker after each request, see ReplDriver.send); any other line
  // ends the loop, back at the REPL's prompt. Ctrl-C raises UserInterrupt only while GETRAW isn't
  // waiting for input; one that comes while it waits is just the character
  // 3, which the reader drops. For the waits on ex/cancel, see harnessMain.
  const SERVE = `module Serve (serve) where

import Control.Exception
import Data.Typeable (cast)
import System.IO

foreign import ccall "GETRAW" c_getRaw :: IO Int

serve :: IO () -> String -> IO ()
serve main token = say ("@@READY" ++ token ++ "@@") >> loop
  where
    loop = do
      l <- request
      case l of
        'r' : t -> one main t >> loop
        ':' : _ -> loop
        _ -> return ()

request :: IO String
request = go []
  where
    go acc = do
      c <- c_getRaw
      if c == 10 || c < 0 then return (reverse acc)
      else if c < 32 then go acc
      else go (toEnum c : acc)

-- Masked but for the harness and the waits. MicroHs takes a pending
-- interrupt as soon as anything unmasks, and the end of a catch handler
-- does (it sets back the masking state its catch began with). Unmasked, an
-- interrupt still pending when the harness throws would land as the first
-- stage's handler ends, outside every catch; masked, it lands in the next
-- stage's restore (real.cjs --serve-mask). None is pending at DONE: each
-- stage ends with a wait that only the interrupt ends.
one :: IO () -> String -> IO ()
one main t = mask $ \\restore -> do
  settle restore (say ("@@RUN" ++ t ++ "@@") >> main) $ \\e ->
    settle restore (say ("*** Exception: " ++ displayException e)) $ \\_ ->
      settle restore (return ()) (\\_ -> return ())
  say ("@@DONE" ++ t ++ "@@")

-- Runs io unmasked and then waits for the cancel's interrupt, if one was
-- sent. Any other exception goes to the handler, which must wait again: io
-- may have thrown before the interrupt landed.
settle :: (IO () -> IO ()) -> IO () -> (SomeException -> IO ()) -> IO ()
settle restore io handler = do
  r <- attempt (restore (io >> waitCancel))
  case r of
    Left e | not (isInterrupt e) -> handler e
    _ -> return ()

say :: String -> IO ()
say s = putStrLn s >> hFlush stdout

-- The whole file is read, so readFile closes it now: "0" == "1" stops at
-- the first character, which would leave it open until a GC finds it.
waitCancel :: IO ()
waitCancel = do
  c <- readFile "ex/cancel"
  if length c \`seq\` c == "1" then waitCancel else return ()

attempt :: IO a -> IO (Either SomeException a)
attempt = try

-- The cancel's interrupt: Ctrl-C is the only source of UserInterrupt, since
-- the user's code can't throw. MicroHs raises it without the
-- SomeAsyncException around it, which fromException looks for.
isInterrupt :: SomeException -> Bool
isInterrupt e@(SomeException x) =
  fromException e == Just UserInterrupt || cast x == Just UserInterrupt
`;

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
      // The serve loop of the module compiled now, once a run has started
      // it: `ready` resolves with null once it reads requests, or with what
      // the REPL printed instead.
      /** @type {{ ready: Promise<string[] | null> } | null} */
      this.serving = null;
      // Whether the REPL has imported Serve.
      this.serveImported = false;
    }

    // Types the serve loop (SERVE). It is compiled as any line the REPL is
    // given, so this is the one per-expression cost a module pays.
    serve() {
      const READY = '@@READY' + newNonce() + '@@';
      const ready = this.driver.open('Serve.serve Harness.main "' + READY.slice(7, -2) + '"')
        .then((/** @type {string[]} */ out) => (out[out.length - 1] === READY ? null : out));
      this.serving = { ready };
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

        let nonce = newNonce();
        /** @type {Record<string, string>} */
        // Harness.hs is written again each run: the user's code runs with
        // IO if it gets past the guard, and could have overwritten it. The
        // same bytes don't make the REPL recompile (it checks by MD5).
        const files = Object.assign({ 'UserParser.hs': req.source, 'Harness.hs': this.harness, 'Serve.hs': SERVE, 'ex/cancel': '0' }, this.engine.files(req, nonce));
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
        // examples changed it is skipped, and the serve loop that the last
        // import started runs the harness again.
        if (this.compiledSource !== req.source) {
          this.compiledSource = null;
          if (this.serving) { this.serving = null; await this.driver.stop(); }
          // Serve is imported once, with the first module.
          /** @type {string[]} */
          let pre = [];
          if (!this.serveImported) {
            pre = await this.driver.command('import Serve');
            this.serveImported = this.compileVerdict(pre).ok;
          }
          const out = pre.concat(await this.driver.command('import Harness'));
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
        // A loop that ended (it shouldn't) is started again once. If it
        // ended after the harness ran, the harness has emptied ex/nonce, so
        // the retry gets the engine's files again with a fresh nonce.
        let out = await this.harnessMain(run, nonce);
        if (out === null && !run.cancelled) {
          nonce = newNonce();
          const again = this.engine.files(req, nonce);
          for (const k of Object.keys(again)) again[k] = wellFormed(again[k]);
          this.driver.writeFiles(again);
          out = await this.harnessMain(run, nonce);
        }
        timings.run = now() - t2;
        if (run.cancelled) return done(await this.cancelled(run));
        if (out === null) return done(this.engine.result([], nonce));
        return done(this.engine.result(out, nonce));
      } finally {
        if (this.current === run) this.current = null;
      }
    }

    // Runs the harness in the serve loop, and makes a cancel interrupt only
    // the user's code. Resolves with what the harness printed, or null if
    // the loop had ended (then the next call starts it again).
    //
    // Ctrl-C sets a flag that MicroHs checks every so often while it
    // evaluates (about every 32 ms), and then throws UserInterrupt where it
    // is, at its next check or as soon as anything unmasks. The REPL catches exceptions only around evaluating an
    // expression (src/MicroHs/Interactive.hs, evalExpr), not while it
    // imports, compiles or reads a line, and an interrupt that lands there
    // ends the REPL ("uncaught exception: user interrupt"). The loop catches
    // it for each request, but it also has places where an interrupt would
    // end it, or land in the next request. So:
    //  - the loop prints a RUN line, inside its catch, before it calls
    //    Harness.main, and Ctrl-C is sent only between that line and the
    //    harness's result, once;
    //  - an interrupt sent just before the harness finishes can still be
    //    pending when it returns or throws, so the request ends with a wait,
    //    still inside the catch, that loops while ex/cancel says "1" until
    //    the pending interrupt ends it. The cancel writes "1" before it
    //    sends Ctrl-C; JavaScript and the wasm share one thread, so the wait
    //    sees "1" only if Ctrl-C has been sent and wasn't used up yet. Every
    //    way out of the request but that interrupt waits again, so it
    //    can't land in DONE or in the loop after it; and the request is
    //    masked outside its catches, so one still pending when a handler
    //    ends (which unmasks) lands in the next catch, not between them.
    // A cancel that comes while the loop is typed and compiled is answered
    // at once: nothing of the user's runs then, and the loop's compile ends
    // on its own; the next run waits for it. The import before it is usually
    // short, but it can loop (MicroHs's instance resolution has no depth
    // limit): then only terminating the worker stops it, which the client
    // does after the cancel's grace.
    //
    // Only stdout lines switch user mode on or off. The user's code writes
    // to stderr (Debug.Trace), and the harness prints its result as one
    // stdout line, so the next stdout line after the RUN line is either the
    // result, ending with END, or the loop's report of an exception the
    // harness doesn't catch (an exception of the parser's is an example of
    // status exception): one reading ex/, before BEGIN, or the interrupt of
    // a cancel, joined to the harness's half-printed line.
    /**
     * @param {RunState} run
     * @param {string} nonce
     * @returns {Promise<string[] | null>}
     */
    async harnessMain(run, nonce) {
      if (!this.serving) this.serve();
      const serving = /** @type {{ ready: Promise<string[] | null> }} */ (this.serving);
      /** @type {() => void} */
      let answer = () => {};
      const asked = new Promise((resolve) => { answer = () => resolve(null); });
      run.interruptNow = answer;
      const failed = await Promise.race([serving.ready, asked]);
      run.interruptNow = () => {};
      if (run.cancelled) return [];
      if (failed) {
        // It didn't start: what the REPL printed says why. The REPL is back
        // at its prompt, and the next run imports again.
        this.serving = null;
        this.compiledSource = null;
        await this.driver.stop();
        return failed;
      }
      // The request lines are typed but only the loop reads them, and END is
      // only printed, by the harness: the nonce is never typed (#32).
      const token = newNonce();
      const RUN = '@@RUN' + token + '@@', DONE = '@@DONE' + token + '@@', END = '@@END' + nonce + '@@';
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
        else if (l.endsWith(END) || l.endsWith(DONE) || l.includes('*** Exception: ')) inUserCode = false;
      };
      try {
        const out = await this.driver.send('r' + token, (/** @type {string} */ l) => l.endsWith(DONE));
        if (out === null) { this.serving = null; return null; }
        // DONE ends a line of its own, or the half line an interrupt left.
        const last = out.length - 1;
        out[last] = out[last].slice(0, -DONE.length);
        return out.filter((l, i) => l !== RUN && !(i === last && l === ''));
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
