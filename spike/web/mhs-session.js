// Drives the MicroHs REPL (emscripten_web build) headlessly.
// Works in a Web Worker (importScripts) and in Node (require).
//
// The REPL reads keystrokes through Module._set_input_char and busy-waits
// with emscripten_sleep(10) when none are queued (ASYNCIFY). Each request
// writes files into MEMFS, then types commands followed by a marker
// expression whose output differs from its echo, so we know when the REPL
// has finished a command.
/* global module */
(function (root) {
  'use strict';

  /**
   * One run: the user's module, the harness (left out when unchanged), the
   * test strings, and the cut for long values (default 200, 0 keeps all).
   * @typedef {{ source: string, harness?: string, examples: string[], limit?: number }} RunRequest
   */

  const BANNER = "Type ':quit' to quit";
  const BEGIN = '@@BEGIN@@', END = '@@END@@';
  const MARKER = ':set -s';

  // The harness prints @@BEGIN@@<json>@@END@@ on one line, and escapes every
  // '@' inside the JSON, so the JSON can't contain either marker. The result
  // is the last line that ends with @@END@@, from its last @@BEGIN@@: text
  // the parser prints (Debug.Trace) comes before it. If the user's parser
  // throws while that line is being printed (undefined, error, head []), the
  // line has @@BEGIN@@ but no @@END@@: that is a runtime error, not a result,
  // and the partial JSON must not be returned.
  function harnessResult(lines, timings) {
    for (let i = lines.length - 1; i >= 0; i--) {
      const line = lines[i];
      const start = line.lastIndexOf(BEGIN);
      if (start >= 0 && line.endsWith(END) && start + BEGIN.length <= line.length - END.length) {
        return { phase: 'run', json: line.slice(start + BEGIN.length, line.length - END.length), timings };
      }
    }
    return { phase: 'runtime-error', output: lines, timings };
  }

  class MhsSession {
    constructor() {
      this.lines = [];
      this.waiters = [];
      this.Module = null;
      this.readyPromise = this.waitFor((l) => l.includes(BANNER));
    }

    // Options to merge into the emscripten Module object before it loads.
    moduleOptions() {
      return {
        print: (s) => this.onLine(s),
        printErr: (s) => this.onLine(s),
      };
    }

    attach(Module) { this.Module = Module; }

    onLine(s) {
      this.lines.push(s);
      for (let i = 0; i < this.waiters.length; i++) {
        const w = this.waiters[i];
        if (w.pred(s)) { this.waiters.splice(i, 1); i--; w.resolve(this.lines.length); }
      }
    }

    waitFor(pred) { return new Promise((resolve) => { this.waiters.push({ pred, resolve }); }); }

    ready() { return this.readyPromise; }

    type(text) {
      const set = this.Module._set_input_char;
      for (const b of new TextEncoder().encode(text)) set(b);
    }

    // Type one REPL line and wait until it has finished. The REPL only reads
    // the next line once the current one is done, and echoes each line as it
    // reads it, so the echo of a no-op marker line (`:set -s`) marks the end.
    // An expression marker would not work: after a failed import every
    // expression fails to compile too. Returns the lines the command printed.
    async command(line) {
      const start = this.lines.length;
      const done = this.waitFor((l) => l === 'mhs> ' + MARKER);
      this.type(line + '\n' + MARKER + '\n');
      const end = await done;
      return this.lines.slice(start, end - 1);
    }

    writeFiles(files) {
      const FS = this.Module.FS;
      for (const [path, data] of Object.entries(files)) {
        const dir = path.split('/').slice(0, -1).join('/');
        if (dir) { try { FS.mkdirTree(dir); } catch (e) { /* exists */ } }
        FS.writeFile(path, data);
      }
    }

    // One run: write the user's module and the examples, (re)compile the
    // harness, run it. Returns { phase, json | diagnostics, timings }.
    // onCompiled(ok), if given, is called as soon as compiling ends, before
    // the harness runs, so the UI can show whether the module type-checks
    // early. It isn't called when only the examples changed.
    /**
     * @param {RunRequest} req
     * @param {(ok: boolean) => void} [onCompiled]
     */
    async run({ source, harness, examples, limit }, onCompiled) {
      const t0 = now();
      const files = { 'UserParser.hs': source, 'ex/n': String(examples.length), 'ex/limit': String(limit ?? 200) };
      if (harness) files['Harness.hs'] = harness;
      examples.forEach((e, i) => { files['ex/' + i] = e; });
      this.writeFiles(files);
      const t1 = now();
      // Importing the same line again makes the REPL revalidate its cache by
      // MD5 and recompile only the modules that changed. It also makes the
      // REPL rebuild its type-checking state for the next expression, which
      // costs about as much as compiling the user's module, so when only the
      // examples changed we skip it.
      const unchanged = this.lastOk && source === this.lastSource && (!harness || harness === this.lastHarness);
      if (!unchanged) {
        this.lastOk = false;
        const compileOut = await this.command('import Harness');
        const errors = compileOut.filter((l) => /error/i.test(l));
        if (errors.length) {
          if (onCompiled) onCompiled(false);
          return { phase: 'compile', diagnostics: compileOut, timings: { write: t1 - t0, compile: now() - t1 } };
        }
        this.lastOk = true;
        this.lastSource = source;
        if (harness) this.lastHarness = harness;
        if (onCompiled) onCompiled(true);
      }
      const t2 = now();
      const runOut = await this.command('Harness.main');
      const t3 = now();
      return harnessResult(runOut, { write: t1 - t0, compile: t2 - t1, run: t3 - t2, total: t3 - t0 });
    }
  }

  // Session for the custom entry point (hs/P101Driver.hs): no REPL, the
  // driver waits for "r\n", recompiles what changed and runs Harness.main.
  class DriverSession extends MhsSession {
    constructor() {
      super();
      this.readyPromise = this.waitFor((l) => l === '@@READY@@');
    }

    /** @param {RunRequest} req */
    async run({ source, harness, examples, limit }) {
      const t0 = now();
      const files = { 'UserParser.hs': source, 'ex/n': String(examples.length), 'ex/limit': String(limit ?? 200) };
      if (harness) files['Harness.hs'] = harness;
      examples.forEach((e, i) => { files['ex/' + i] = e; });
      this.writeFiles(files);
      const t1 = now();
      const start = this.lines.length;
      const done = this.waitFor((l) => l === '@@DONE@@');
      this.type('r\n');
      const end = await done;
      const t2 = now();
      const out = this.lines.slice(start, end - 1);
      const tl = out.find((l) => l.startsWith('@@TIMES@@'));
      const [c, r] = tl ? tl.split(' ').slice(1).map(Number) : [NaN, NaN];
      const timings = { write: t1 - t0, compile: c, run: r, total: t2 - t0 };
      const body = out.filter((l) => !l.startsWith('@@TIMES@@'));
      if (body[0] === '@@COMPILE-ERROR@@') return { phase: 'compile', diagnostics: body.slice(1), timings };
      return harnessResult(body, timings);
    }
  }

  // performance is a global in browsers, workers and Node 16 and later.
  function now() { return performance.now(); }

  if (typeof module !== 'undefined' && module.exports) module.exports = { MhsSession, DriverSession };
  else { root.MhsSession = MhsSession; root.DriverSession = DriverSession; }
})(typeof self !== 'undefined' ? self : globalThis);
