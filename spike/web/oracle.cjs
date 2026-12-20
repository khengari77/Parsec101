// The browser build as a test oracle for test/Differential.hs (QuickCheck).
// Boots the web build in Node (same wasm, same MhsSession as the worker) and
// answers one request per stdin line:
//   in:  {"suffix": "<text appended to the grammar source>", "inputs": ["...", ...]}
//   Values are compared whole: the harness's 200-character cut is off here.
//   out: two lines: the phase (run | compile | runtime-error | crash), then the
//        harness JSON (or "" when there is none)
// Usage: node web/oracle.cjs BUILD_DIR GRAMMAR_DIR [HEAP]
const fs = require('fs'), path = require('path'), readline = require('readline');
const { boot } = require('./node-run.cjs');

(async () => {
  const [buildDir, gdir, heap = '32M'] = process.argv.slice(2);
  const base = fs.readFileSync(path.join(gdir, 'UserParser.hs'), 'utf8');
  const harness = fs.readFileSync(path.join(__dirname, '..', 'hs', 'Harness.hs'), 'utf8');
  const { s } = await boot(path.resolve(buildDir), heap);
  process.stdout.write('ready\n');
  const rl = readline.createInterface({ input: process.stdin });
  let queue = Promise.resolve();
  rl.on('line', (line) => {
    queue = queue.then(async () => {
      const req = JSON.parse(line);
      const r = await s.run({ source: base + (req.suffix || ''), harness, examples: req.inputs, limit: 0 });
      process.stdout.write(r.phase + '\n' + (r.json || '') + '\n');
    });
  });
  // Exit only once everything written so far has reached the pipe.
  rl.on('close', () => queue.then(() => process.stdout.write('', () => process.exit(0))));
})().catch((e) => { console.error(e); process.exit(1); });
