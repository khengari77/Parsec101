'use strict';
// What writing the harness's result costs on a MicroHs web build, in Node,
// way by way (spike/bench/EmitBench.hs says what each way is):
//   node spike/bench/emit-cost.cjs BUILD/parsec [RUNS]
// For the json grammar's examples and for runtime-cost.cjs's long input at
// cap 2,000, it prints, per way, the milliseconds of RUNS runs (5 by
// default) of: the document built and written one example at a time and
// read back by the host, as a run would (e2e); the writing alone, of a
// document built first (write); and, for the UTF-8 encoders, the encoding
// alone. The host's part (finding the line, or reading the file, and
// decoding it) is in e2e and in write. Each way's result is checked against
// the harness's own, on those inputs and on one with non-ASCII text.
const fs = require('fs');
const path = require('path');
const root = path.resolve(__dirname, '../..');
const { boot } = require(path.join(root, 'runtime/node/host.cjs'));
const engine = require(path.join(root, 'runtime/worker/engine-v1.js'));

const build = process.argv[2];
const RUNS = Number(process.argv[3] || 5);
if (!build) {
  console.error('usage: node spike/bench/emit-cost.cjs BUILD/parsec [RUNS]');
  process.exit(2);
}

const WAYS = ['a', 'b', 'c', 'cbin', 'd', 'e', 'e2'];
const ENCODERS = ['packUTF8', 'text', 'hand'];

(async () => {
  const h = await boot({ build, heap: '32M', stack: '4M' });
  const { driver } = h;
  const FS = driver.Module.FS;
  const src = fs.readFileSync(path.join(root, 'spike/grammars/json/UserParser.hs'), 'utf8');
  const ex = JSON.parse(fs.readFileSync(path.join(root, 'spike/grammars/json/examples.json'), 'utf8'));
  const long = '[' + Array.from({ length: 400 }, (_, i) => `{"k${i}": [${i}, true, null, "s"]}`).join(', ') + ']';
  let id = 1;
  const run = (examples, options = {}) => h.runtime.run({ runId: id++, source: src, examples, options }, () => {});

  const ms = (/** @type {number} */ t) => Math.round(t);
  const median = (/** @type {number[]} */ xs) => { const s = [...xs].sort((x, y) => x - y); return s[s.length >> 1]; };
  const time = () => Number(FS.readFile('bench/t', { encoding: 'utf8' })) / 1000;

  // What the host gets from a way's output: the result line, from stdout or
  // from the file.
  /** @param {string} way @param {string[]} lines @param {string} nonce */
  function read(way, lines, nonce) {
    if (way === 'd') {
      if (!lines.includes('@@FILE@@')) return { phase: 'no file line' };
      lines = FS.readFile('bench/out', { encoding: 'utf8' }).split('\n');
    }
    return engine.result(lines, nonce);
  }

  // Loaded once, after the first run has compiled UserParser.hs.
  /** @type {Promise<void> | null} */
  let loading = null;
  const load = async () => {
    driver.writeFiles({ 'EmitBench.hs': fs.readFileSync(path.join(__dirname, 'EmitBench.hs'), 'utf8'), 'bench/t': '' });
    const out = await driver.command('import EmitBench');
    if (out.some((/** @type {string} */ l) => /error/i.test(l))) throw new Error(out.join('\n'));
  };
  /** @param {string} name @param {string[]} examples @param {object} options @param {boolean} timing */
  async function payload(name, examples, options, timing) {
    const t = performance.now();
    const ref = await run(examples, options);
    const refMs = performance.now() - t;
    if (ref.phase !== 'run') throw new Error(name + ': ' + JSON.stringify(ref));
    if (!loading) loading = load();
    await loading;
    const nonce = FS.readFile('ex/nonce', { encoding: 'utf8' });
    console.log(`\n${name}: ${ref.json.length} characters, ${Buffer.byteLength(ref.json)} bytes; the harness's run: ${ms(refMs)} ms`);
    /** @type {Record<string, { e2e: number[], write: number[], same: boolean }>} */
    const got = Object.fromEntries(WAYS.map((w) => [w, { e2e: [], write: [], same: true }]));
    // Round by round, every way in each, so that a slow spell of the
    // machine falls on all of them alike.
    for (let i = 0; i < (timing ? RUNS : 1); i++) {
      for (const way of WAYS) {
        const g = got[way];
        const t0 = performance.now();
        const r = read(way, await driver.command('EmitBench.e_' + way), nonce);
        g.e2e.push(performance.now() - t0);
        g.same = g.same && r.phase === 'run' && r.json === ref.json;
        if (!timing) continue;
        const wl = await driver.command('EmitBench.w_' + way);
        const t1 = performance.now();
        const w = read(way, wl, nonce);
        g.write.push(time() + performance.now() - t1);
        g.same = g.same && w.phase === 'run' && w.json === ref.json;
      }
    }
    const show = (/** @type {number[]} */ xs) => `median ${ms(median(xs))} [${xs.map(ms).join(' ')}]`;
    for (const way of WAYS) {
      const g = got[way];
      console.log(`  ${way.padEnd(5)} ${g.same ? 'same' : 'DIFFERENT'}` +
        (timing ? `  e2e ${show(g.e2e)}  write ${show(g.write)}` : ''));
    }
    if (timing) {
      /** @type {Record<string, number[]>} */
      const xs = Object.fromEntries(ENCODERS.map((e) => [e, []]));
      for (let i = 0; i < RUNS; i++) {
        for (const enc of ENCODERS) { await driver.command('EmitBench.enc_' + enc); xs[enc].push(time()); }
      }
      for (const enc of ENCODERS) console.log(`  encode ${enc.padEnd(8)} ${show(xs[enc])}`);
    }
  }

  await payload('json examples', ex, {}, true);
  await payload('long input, cap 2000', [long], { cap: 2000 }, true);
  await payload('non-ASCII (results only)', ['"h\u00e9llo \u2713 \ud834\udd1e"', '[1, "\u00fc"]', '"\u00e9'], {}, false);
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
