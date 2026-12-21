'use strict';
// Where a run's time goes in the runtime, in Node, on a MicroHs build:
//   node spike/bench/runtime-cost.cjs BUILD/parsec [OUT]
// Prints the first run's timings, the mean of 10 example-only runs (the edit
// that only changes test strings), and runs on a long input at cap 2,000 and
// 50,000. With OUT, writes the long input and its traces there, for
// ui/e2e/perf.cjs.
const fs = require('fs');
const path = require('path');
const root = path.resolve(__dirname, '../..');
const { boot } = require(path.join(root, 'runtime/node/host.cjs'));

const build = process.argv[2];
const out = process.argv[3];
if (!build) {
  console.error('usage: node spike/bench/runtime-cost.cjs BUILD/parsec [OUT]');
  process.exit(2);
}

(async () => {
  const h = await boot({ build, heap: '32M', stack: '4M' });
  console.log(`boot ${Math.round(h.bootMs)} ms`);
  const src = fs.readFileSync(path.join(root, 'spike/grammars/json/UserParser.hs'), 'utf8');
  const ex = JSON.parse(fs.readFileSync(path.join(root, 'spike/grammars/json/examples.json'), 'utf8'));
  let id = 1;
  const run = (examples, options = {}) => h.runtime.run({ runId: id++, source: src, examples, options }, () => {});

  const first = await run(ex);
  console.log(`first run: ${first.phase}, ${first.json?.length} bytes, ${JSON.stringify(first.timings)}`);

  const N = 10;
  const sum = {};
  for (let i = 0; i < N; i++) {
    const r = await run(ex.map((e) => e + ' '.repeat(1 + (i % 3))));
    for (const [k, v] of Object.entries(r.timings)) sum[k] = (sum[k] || 0) + v;
  }
  const mean = Object.fromEntries(Object.entries(sum).map(([k, v]) => [k, Math.round(v / N)]));
  console.log(`example-only run, mean of ${N}: ${JSON.stringify(mean)}`);

  const long = '[' + Array.from({ length: 400 }, (_, i) => `{"k${i}": [${i}, true, null, "s"]}`).join(', ') + ']';
  if (out) {
    fs.mkdirSync(out, { recursive: true });
    fs.writeFileSync(path.join(out, 'long-input.txt'), long);
  }
  for (const cap of [2000, 50000]) {
    const r = await run([long], { cap });
    console.log(`long input (${long.length} chars), cap ${cap}: ${r.phase}, ${r.json?.length} bytes, ${JSON.stringify(r.timings)}`);
    if (out && r.phase === 'run') fs.writeFileSync(path.join(out, `long-cap${cap}.json`), r.json);
  }
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
