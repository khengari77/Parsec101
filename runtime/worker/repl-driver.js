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
      // What open() resolves with, while its command runs.
      /** @type {Promise<string[]> | null} */
      this.opened = null;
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
        const marker = newMarker();
        // collect() drops the lines once it has them: nothing reads a
        // finished command's lines again, and a run's result is one line of
        // up to megabytes, so a long session would keep every line the REPL
        // ever printed.
        const out = await this.collect(line + '\n' + marker + '\n', (l) => l === PROMPT + marker);
        return out.slice(0, -1);
      } finally {
        this.busy = false;
      }
    }

    // A command that reads lines of its own once it runs (the runtime's serve
    // loop): types `line` and resolves with what was printed up to the first
    // stdout line after its echo, which says whether it started. The REPL
    // stays busy until stop(). Its echo comes as the REPL reads it, before
    // the compile, and nothing else is printed until the command runs or
    // fails to compile.
    /** @param {string} line */
    open(line) {
      if (this.busy) throw new Error('ReplDriver: a command is already running');
      this.busy = true;
      let echoed = false;
      this.opened = this.collect(line + '\n', (l) => {
        if (echoed) return true;
        echoed = l === PROMPT + line;
        return false;
      });
      return this.opened;
    }

    // Types one line for the command open() started, and resolves with what
    // was printed up to the first stdout line for which `end` holds, or null
    // if the command ended before it printed that: then this waits for the
    // REPL to be done and ends the open command too. A marker line follows
    // `line`, which the command must skip: if the command had ended before
    // it read `line`, or ends while it reads or runs it, the REPL reads the
    // marker and echoes it, and only then.
    /**
     * @param {string} line
     * @param {(s: string) => boolean} end
     * @returns {Promise<string[] | null>}
     */
    async send(line, end) {
      if (!this.opened) throw new Error('ReplDriver: no open command');
      await this.opened;
      const marker = newMarker();
      const out = await this.collect(line + '\n' + marker + '\n', (l) => end(l) || l === PROMPT + marker);
      if (out[out.length - 1] !== PROMPT + marker) return out;
      await this.stop();
      return null;
    }

    // Ends the open command by typing an empty line, which it takes as the end
    // and the REPL as nothing, so it does no harm if the command had ended.
    async stop() {
      if (!this.opened) throw new Error('ReplDriver: no open command');
      try {
        await this.opened;
        const marker = newMarker();
        await this.collect('\n' + marker + '\n', (l) => l === PROMPT + marker);
      } finally {
        this.opened = null;
        this.busy = false;
      }
    }

    // Types text and resolves with the lines printed from now up to the first
    // stdout line for which `end` holds, which it includes. They are dropped
    // from `lines`, as a command's are.
    /**
     * @param {string} text
     * @param {(s: string) => boolean} end
     */
    async collect(text, end) {
      const start = this.lines.length;
      const done = this.waitFor((l, err) => !err && end(l));
      this.type(text);
      const n = await done;
      const out = this.lines.slice(start, n);
      this.lines = [];
      return out;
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
