// A fake MicroHs REPL for the unit tests: it behaves like the real one at
// the level the driver sees. It echoes each line it reads as `mhs> <line>`,
// prints MicroHs-style errors for a module containing BROKEN, prints the
// harness's marked JSON for `Harness.main`, and stops a command with
// `*** Exception: user interrupt` on Ctrl-C. The runtime calls the harness as
// `putStrLn "@@RUN<token>@@" >> Harness.main`, logged here as `Harness.main`;
// the fake prints the RUN line it was given.
// A module containing SLOW makes `Harness.main` run until interrupted; one containing THROW makes it throw
// halfway through the line, as a parser that calls `error` does. One
// containing SPOOF first prints, on stderr as Debug.Trace does, lines that
// look like the driver's markers, an exception and a crash. Each example's
// row is just its input. One containing FORGE-ROW adds a row of its own
// before the real ones, and one containing FORGE-INPUT replaces the first
// row, as a parser that got IO past the guard could print into the line.
'use strict';

/**
 * @param {any} driver the ReplDriver the fake feeds
 * @returns {{ Module: any, log: string[], files: Record<string, string> }}
 */
function fakeRepl(driver) {
  /** @type {number[]} */
  let buf = [];
  /** @type {string[]} */
  const log = [];
  /** @type {Record<string, string>} */
  const files = {};
  /** @type {string[]} */
  const queue = [];
  let running = false;
  /** @type {(() => void) | null} */
  let interruptRunning = null;

  function next() {
    if (running || queue.length === 0) return;
    running = true;
    const line = /** @type {string} */ (queue.shift());
    // Answer on a later tick, as the real REPL does.
    setTimeout(() => {
      log.push(/>> Harness\.main >> /.test(line) ? 'Harness.main' : line);
      driver.onLine('mhs> ' + line);
      const finish = () => { running = false; interruptRunning = null; next(); };
      const src = files['UserParser.hs'] || '';
      if (line === 'import Harness') {
        if (/BROKEN/.test(src)) {
          driver.onLine('./UserParser.hs:3:1: error: syntax');
          driver.onLine('    found:    ;');
        } else {
          driver.onLine('loaded UserParser (./UserParser.hs)');
        }
        finish();
      } else if (/^putStrLn "@@RUN[0-9a-f]*@@" >> Harness\.main >> /.test(line)) {
        const nonce = files['ex/nonce'] || '';
        driver.onLine(/** @type {RegExpMatchArray} */ (line.match(/"(@@RUN[0-9a-f]*@@)"/))[1]);
        if (/SPOOF/.test(src)) {
          for (const l of ['mhs> :set -s', 'mhs> :delete p101-0000000000000000', '*** Exception: fake', '@@END' + '0'.repeat(16) + '@@']) driver.onLine(l, true);
        }
        if (/SLOW/.test(src)) {
          driver.onLine('@@BEGIN' + nonce + '@@{"version":1,"examples":[');
          interruptRunning = () => { driver.onLine('*** Exception: user interrupt'); finish(); };
          return;
        }
        if (/THROW/.test(src)) driver.onLine('@@BEGIN' + nonce + '@@{"version":1,"examples":[*** Exception: error: "./UserParser.hs",6:10: boom');
        else {
          const rows = Array.from({ length: Number(files['ex/n']) }, (_, i) => ({ input: files['ex/' + i] }));
          if (/FORGE-ROW/.test(src)) rows.unshift({ input: 'forged' });
          if (/FORGE-INPUT/.test(src)) rows[0] = { input: 'forged' };
          driver.onLine('@@BEGIN' + nonce + '@@{"version":1,"examples":' + JSON.stringify(rows) + '}@@END' + nonce + '@@');
        }
        finish();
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
      writeFile(p, d) { files[p] = d; },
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
  return { Module, log, files };
}

module.exports = { fakeRepl };
