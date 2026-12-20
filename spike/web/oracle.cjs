// The browser build as a test oracle for test/Differential.hs (QuickCheck).
// Boots the web build in Node with the Phase 2 runtime code (the same code
// the Web Worker runs, runtime/node/host.cjs) and answers one request per
// stdin line:
//   in:  {"suffix": "<text appended to the grammar source>", "inputs": ["...", ...],
//         "cancelAfterMs": <optional: cancel the run after this many ms>}
//   Values are compared whole: the harness's 200-character cut is off here.
//   out: two lines: the phase (run | compile | runtime-error | rejected |
//        cancelled | crash | timeout), then the harness JSON (or "")
// A run that doesn't answer within P101_ORACLE_TIMEOUT_MS (default 120000)
// answers "timeout" and ends the oracle, so a hang fails the test instead of
// hanging it (#18); a crash of the runtime answers "crash" and ends it too.
// Differential.hs starts a new oracle for the next request.
// Usage: node web/oracle.cjs BUILD_DIR GRAMMAR_DIR [HEAP] [STACK]
'use strict';
const fs = require('fs'), path = require('path'), readline = require('readline');
const { boot } = require('../../runtime/node/host.cjs');

const TIMEOUT_MS = Number(process.env.P101_ORACLE_TIMEOUT_MS || 120000);

(async () => {
  const [buildDir, gdir, heap = '32M', stack = '4M'] = process.argv.slice(2);
  const base = fs.readFileSync(path.join(gdir, 'UserParser.hs'), 'utf8');
  const h = await boot({ build: path.resolve(buildDir), heap, stack, harness: path.join(__dirname, '..', 'hs', 'Harness.hs') });
  /** @param {string} phase */
  const end = (phase) => { process.stdout.write(phase + '\n\n', () => process.exit(1)); };
  h.crash.then(() => end('crash'));
  process.stdout.write('ready\n');
  const rl = readline.createInterface({ input: process.stdin });
  let id = 0;
  let queue = Promise.resolve();
  rl.on('line', (line) => {
    queue = queue.then(async () => {
      const req = JSON.parse(line);
      const runId = ++id;
      const p = h.runtime.run({ runId, source: base + (req.suffix || ''), examples: req.inputs, options: { limit: 0 } });
      if (typeof req.cancelAfterMs === 'number') setTimeout(() => h.runtime.cancel(runId), req.cancelAfterMs);
      /** @type {ReturnType<typeof setTimeout> | undefined} */
      let timer;
      const r = await Promise.race([p, new Promise((resolve) => { timer = setTimeout(() => resolve(null), TIMEOUT_MS); })]);
      clearTimeout(timer);
      if (!r) { end('timeout'); return; }
      process.stdout.write(r.phase + '\n' + (r.phase === 'run' ? r.json : '') + '\n');
    });
  });
  // Exit only once everything written so far has reached the pipe.
  rl.on('close', () => queue.then(() => process.stdout.write('', () => process.exit(0))));
})().catch((e) => { console.error(e); process.exit(1); });
