// A fake MicroHs REPL for the unit tests: it behaves like the real one at
// the level the driver sees. It echoes each line it reads as `mhs> <line>`,
// prints MicroHs-style errors for a module containing BROKEN, and runs the
// runtime's serve loop: `Serve.serve Harness.main "<token>"` prints
// @@READY<token>@@ and
// then reads lines itself, without echoing them. Each `r<t>` runs the
// harness between @@RUN<t>@@ and @@DONE<t>@@, logged as `Harness.main`;
// any other line ends the loop, logged as `stop`. Ctrl-C ends a running
// harness (the loop catches it and prints DONE); while the loop waits for
// a line it does nothing, as in the real one. The old one-shot expression,
// `putStrLn "@@RUN<token>@@" >> Harness.main >> ...`, also works, so a test
// can show what a runtime that types it does.
// A module containing SLOW makes the harness run until interrupted; one containing THROW makes it throw
// halfway through the line, as a parser that calls `error` does. One
// containing SPOOF first prints, on stderr as Debug.Trace does, lines that
// look like the driver's markers, an exception and a crash. Each example's
// row is just its input. With FAILSERVE the loop stops at once with an
// exception, and with DIE it ends after each request, as if an interrupt
// had got past its catch.
//
// With { history: true } it also keeps ~/.mhsi as MicroHs's line editor
// does: it reads the whole file at each prompt and, when a line ends,
// writes back what it read plus that line.
//
// control.die makes the serve loop end once, as an interrupt that got past
// its catches would: 'before-done' after the harness, before DONE;
// 'mid-request' after it read the first 5 bytes of a request, so the REPL
// reads the rest.
//
// While control.holdReady is set, the serve loop's compile doesn't end: it
// prints @@READY only when the test calls control.releaseReady(), as the
// real one does 1 to 4 s after it is typed.
'use strict';
// emscripten's HOME is /home/web_user.
const HISTORY = '/home/web_user/.mhsi';

/**
 * @param {any} driver the ReplDriver the fake feeds
 * @param {{ history?: boolean }} [opts]
 * @returns {{ Module: any, log: string[], files: Record<string, string>, links: Record<string, string>, control: { holdReady: boolean, releaseReady: (() => void) | null, die: 'before-done' | 'mid-request' | null } }}
 */
function fakeRepl(driver, { history = false } = {}) {
  /** @type {number[]} */
  let buf = [];
  /** @type {string[]} */
  const log = [];
  /** @type {Record<string, string>} */
  const files = {};
  // Symbolic links: path -> target. Only /dev/null is a target that works.
  /** @type {Record<string, string>} */
  const links = {};
  const readHistory = () => (links[HISTORY] === '/dev/null' ? '' : files[HISTORY] ?? '');
  // What the line editor read at the last prompt.
  let held = '';
  /** @type {string[]} */
  const queue = [];
  let running = false;
  /** @type {(() => void) | null} */
  let interruptRunning = null;

  /** @type {{ holdReady: boolean, releaseReady: (() => void) | null, die: 'before-done' | 'mid-request' | null }} */
  const control = { holdReady: false, releaseReady: null, die: null };

  // The token of the serve loop while it reads lines.
  /** @type {string | null} */
  let serving = null;

  // Prints what Harness.main prints, then calls done; null if it waits for
  // Ctrl-C (SLOW), when interruptRunning ends it.
  /**
   * @param {string} runLine
   * @param {(interrupted: boolean) => void} done
   */
  function harness(runLine, done) {
    const nonce = files['ex/nonce'] || '';
    // Run.hs empties it once read, before the user's parser runs (#32).
    files['ex/nonce'] = '';
    const src = files['UserParser.hs'] || '';
    // MicroHs keeps a Ctrl-C pending until its next check, so one sent as
    // the RUN line is read (the runtime may send it from that line's hook)
    // still interrupts the harness.
    let interrupted = false;
    /** @type {(() => void) | null} */
    let wake = null;
    interruptRunning = () => { interrupted = true; if (wake) wake(); };
    driver.onLine(runLine);
    if (/SPOOF/.test(src)) {
      for (const l of ['mhs> :set -s', 'mhs> :delete p101-0000000000000000', '*** Exception: fake', '@@END' + '0'.repeat(16) + '@@']) driver.onLine(l, true);
    }
    if (/SLOW/.test(src)) {
      driver.onLine('@@BEGIN' + nonce + '@@{"version":1,"examples":[');
      if (interrupted) done(true);
      else wake = () => done(true);
      return;
    }
    if (/THROW/.test(src)) driver.onLine('@@BEGIN' + nonce + '@@{"version":1,"examples":[*** Exception: error: "./UserParser.hs",6:10: boom');
    else driver.onLine('@@BEGIN' + nonce + '@@{"version":1,"examples":' + JSON.stringify(Array.from({ length: Number(files['ex/n']) }, (_, i) => ({ input: files['ex/' + i] }))) + '}@@END' + nonce + '@@');
    done(false);
  }

  function next() {
    if (running || queue.length === 0) return;
    running = true;
    const line = /** @type {string} */ (queue.shift());
    // Answer on a later tick, as the real REPL does.
    setTimeout(() => {
      const finish = () => { running = false; interruptRunning = null; if (history) held = readHistory(); next(); };
      const src = files['UserParser.hs'] || '';
      if (serving !== null) {
        // The loop reads the line: no echo, nothing saved to the history.
        if (line.startsWith(':')) { finish(); return; }
        const t = /^r([0-9a-f]+)$/.exec(line);
        if (!t) { log.push('stop'); serving = null; finish(); return; }
        if (control.die === 'mid-request') {
          control.die = null;
          serving = null;
          driver.onLine('*** Exception: user interrupt');
          queue.unshift(line.slice(5));
          finish();
          return;
        }
        log.push('Harness.main');
        harness('@@RUN' + t[1] + '@@', () => {
          if (control.die === 'before-done') {
            control.die = null;
            serving = null;
            driver.onLine('*** Exception: user interrupt');
            finish();
            return;
          }
          driver.onLine('@@DONE' + t[1] + '@@');
          if (/DIE/.test(src)) { serving = null; driver.onLine('*** Exception: user interrupt'); }
          finish();
        });
        return;
      }
      log.push(/>> Harness\.main >> /.test(line) ? 'Harness.main' : /^Serve\.serve Harness\.main /.test(line) ? 'Serve.serve' : line);
      driver.onLine('mhs> ' + line);
      if (history) Module.FS.writeFile(HISTORY, held + line + '\n');
      const serve = /^Serve\.serve Harness\.main "([0-9a-f]+)"$/.exec(line);
      if (line === 'import Serve') {
        finish();
      } else if (line === 'import Harness') {
        if (/BROKEN/.test(src)) {
          driver.onLine('./UserParser.hs:3:1: error: syntax');
          driver.onLine('    found:    ;');
        } else {
          driver.onLine('loaded UserParser (./UserParser.hs)');
        }
        finish();
      } else if (serve) {
        const ready = () => {
          if (/FAILSERVE/.test(src)) driver.onLine('*** Exception: serve failed');
          else { driver.onLine('@@READY' + serve[1] + '@@'); serving = serve[1]; }
          finish();
        };
        if (control.holdReady) control.releaseReady = () => { control.releaseReady = null; ready(); };
        else ready();
      } else if (/^putStrLn "@@RUN[0-9a-f]*@@" >> Harness\.main >> /.test(line)) {
        harness(/** @type {RegExpMatchArray} */ (line.match(/"(@@RUN[0-9a-f]*@@)"/))[1], (interrupted) => {
          if (interrupted) driver.onLine('*** Exception: user interrupt');
          finish();
        });
      } else {
        finish();
      }
    }, 1);
  }

  const Module = {
    FS: {
      mkdirTree() {},
      /**
       * @param {string} p
       * @param {string} d
       */
      writeFile(p, d) { if (links[p] !== '/dev/null') files[p] = d; },
      /** @param {string} p */
      unlink(p) {
        if (p in links) { delete links[p]; return; }
        if (!(p in files)) throw new Error('ENOENT ' + p);
        delete files[p];
      },
      /**
       * @param {string} target
       * @param {string} p
       */
      symlink(target, p) {
        if (p in files || p in links) throw new Error('EEXIST ' + p);
        links[p] = target;
      },
    },
    /** @param {number} b */
    _set_input_char(b) {
      if (b === 3) {
        log.push('^C');
        if (interruptRunning) { const f = interruptRunning; setTimeout(f, 1); }
        return;
      }
      if (b !== 10) { buf.push(b); return; }
      queue.push(Buffer.from(buf).toString('utf8'));
      buf = [];
      next();
    },
  };
  driver.attach(Module);
  return { Module, log, files, links, control };
}

module.exports = { fakeRepl, HISTORY };
