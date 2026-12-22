// Drives the MicroHs REPL (the emscripten_web build) headlessly. From the
// Phase 0 spike's MhsSession (spike/web/mhs-session.js), without the run
// logic, which is in runtime.js.
//
// The REPL reads keystrokes through Module._set_input_char and busy-waits
// with emscripten_sleep(10) when none are queued (ASYNCIFY). After each
// command the driver types a marker line, `:delete p101-<random hex>`: the
// REPL reads a line only once the previous one has finished, and echoes each
// line as it reads it, so the echo of the marker marks the end of the
// command. `:delete PRE` drops the definitions whose line starts with PRE;
// none do, so it changes nothing and prints nothing. An expression marker
// would not work: after a failed import every expression fails to compile
// too.
//
// The marker is fresh for each command and is never written anywhere the
// user's code can read (it only goes into the REPL's input queue), so output
// from the user's code can't end a command early. Only stdout can end one:
// the REPL echoes on stdout, and Debug.Trace writes to stderr.
//
// Ctrl-C (character 3) makes MicroHs throw UserInterrupt in the running
// Haskell code at its next check (src/runtime/unix/extra.c, set_input_char,
// at the pinned commit). The character itself also lands in the input queue,
// where the REPL's line editor ignores it (SimpleReadline: a control
// character it doesn't know is a no-op). Where an interrupt is safe to send
// is the runtime's business (runtime.js, harnessMain); the driver only
// refuses to send one when no command is running.
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  const BANNER = "Type ':quit' to quit";
  const PROMPT = 'mhs> ';
  // The REPL's history file: $HOME/.mhsi, and emscripten's HOME.
  const HISTORY = '/home/web_user/.mhsi';

  // A marker line no one can guess: 16 random hex digits.
  function newMarker() {
    const b = new Uint8Array(8);
    globalThis.crypto.getRandomValues(b);
    return ':delete p101-' + Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  }

  class ReplDriver {
    constructor() {
      // The lines printed since the last command finished (before the first
      // command: since the start).
      /** @type {string[]} */
      this.lines = [];
      /** @type {{ pred: (s: string, err: boolean) => boolean, resolve: (n: number) => void }[]} */
      this.waiters = [];
      /** @type {any} */
      this.Module = null;
      this.busy = false;
      // Called with each line and whether it came on stderr.
      /** @type {((s: string, err: boolean) => void) | null} */
      this.lineHook = null;
      this.readyPromise = this.waitFor((l) => l.includes(BANNER)).then((n) => { this.dropHistory(); return n; });
    }

    // MicroHs's line editor reads all of ~/.mhsi before each prompt and
    // writes it all back, plus the new line, after each one, and never trims
    // it (getInputLineHistComp, mhs/System/Console/SimpleReadline.hs). Each
    // run types two lines, so every run read and wrote a longer file than
    // the last. The file becomes a link to /dev/null: it reads as empty and
    // writes go nowhere. Emptying it between commands wouldn't do: the
    // editor writes back the history it read at the prompt.
    dropHistory() {
      const FS = this.Module.FS;
      try { FS.unlink(HISTORY); } catch (e) { /* not written yet */ }
      FS.symlink('/dev/null', HISTORY);
    }

    // Options to merge into the emscripten Module object before it loads.
    moduleOptions() {
      return {
        /** @param {string} s */
        print: (s) => this.onLine(s, false),
        /** @param {string} s */
        printErr: (s) => this.onLine(s, true),
      };
    }

    /** @param {any} Module */
    attach(Module) { this.Module = Module; }

    /**
     * @param {string} s
     * @param {boolean} [err] whether it came on stderr
     */
    onLine(s, err = false) {
      this.lines.push(s);
      if (this.lineHook) this.lineHook(s, err);
      for (let i = 0; i < this.waiters.length; i++) {
        const w = this.waiters[i];
        if (w.pred(s, err)) { this.waiters.splice(i, 1); i--; w.resolve(this.lines.length); }
      }
    }

    /**
     * @param {(s: string, err: boolean) => boolean} pred
     * @returns {Promise<number>} the number of lines printed so far, once a line matches
     */
    waitFor(pred) { return new Promise((resolve) => { this.waiters.push({ pred, resolve }); }); }

    ready() { return this.readyPromise; }

    /** @param {string} text */
    type(text) {
      const set = this.Module._set_input_char;
      for (const b of new TextEncoder().encode(text)) set(b);
    }

    // Types one REPL line and waits until it has finished. Returns the lines
    // the command printed, without the echo of the marker.
    /** @param {string} line */
    async command(line) {
      if (this.busy) throw new Error('ReplDriver: a command is already running');
      this.busy = true;
      try {
        const start = this.lines.length;
        const marker = newMarker();
        const done = this.waitFor((l, err) => !err && l === PROMPT + marker);
        this.type(line + '\n' + marker + '\n');
        const end = await done;
        return this.lines.slice(start, end - 1);
      } finally {
        // Nothing reads a finished command's lines again, and a run's result
        // is one line of up to megabytes: drop them, or a long session keeps
        // every line the REPL ever printed.
        this.lines = [];
        this.busy = false;
      }
    }

    // Sends Ctrl-C, but only while a command is running. Returns whether it did.
    interrupt() {
      if (!this.busy) return false;
      this.Module._set_input_char(3);
      return true;
    }

    /** @param {Record<string, string>} files */
    writeFiles(files) {
      const FS = this.Module.FS;
      for (const [path, data] of Object.entries(files)) {
        const dir = path.split('/').slice(0, -1).join('/');
        if (dir) { try { FS.mkdirTree(dir); } catch (e) { /* exists */ } }
        FS.writeFile(path, data);
      }
    }

    /** @param {string[]} paths files to remove; one that is already gone is skipped */
    removeFiles(paths) {
      const FS = this.Module.FS;
      for (const path of paths) {
        try { FS.unlink(path); } catch (e) { /* gone */ }
      }
    }
  }

  if (typeof module !== 'undefined' && module.exports) module.exports = { ReplDriver, PROMPT, HISTORY };
  else root.ReplDriver = ReplDriver;
})(typeof self !== 'undefined' ? self : globalThis);
