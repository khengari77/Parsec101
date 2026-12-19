// Runs many warm edits in one session and reports the wasm memory size, to
// see whether a long-lived worker grows until it hits the memory cap.
// Usage: node web/leak-test.cjs BUILD_DIR GRAMMAR_DIR RUNS [HEAP]
const fs = require('fs'), path = require('path');
/** @type {WebAssembly.Memory | null} */
let memory = null;
/** @type {any} */
const wasm = WebAssembly;
const inst = wasm.instantiate;
wasm.instantiate = async (/** @type {any[]} */ ...a) => {
  const r = await inst.apply(wasm, a);
  const exp = (r.instance || r).exports;
  for (const v of Object.values(exp)) if (v instanceof WebAssembly.Memory) memory = v;
  return r;
};
const { boot } = require('./node-run.cjs');
(async () => {
  const [buildDir, gdir, runs = '300', heap = '32M'] = process.argv.slice(2);
  const { s } = await boot(path.resolve(buildDir), heap);
  const source = fs.readFileSync(path.join(gdir, 'UserParser.hs'), 'utf8');
  const harness = fs.readFileSync(path.join(__dirname, '..', 'hs', 'Harness.hs'), 'utf8');
  const examples = JSON.parse(fs.readFileSync(path.join(gdir, 'examples.json'), 'utf8'));
  const mb = () => (memory ? memory.buffer.byteLength / 1048576 : NaN).toFixed(0);
  console.log('run 0 memory MB', mb());
  process.on('uncaughtException', (e) => { console.log('CRASH', String(e).slice(0, 120)); process.exit(2); });
  for (let i = 1; i <= Number(runs); i++) {
    const t = performance.now();
    const r = await s.run({ source: source + '\n-- ' + i + '\n', harness, examples });
    if (i % 10 === 0 || r.phase !== 'run') console.log('run', i, r.phase, 'memory MB', mb(), 'ms', (performance.now() - t).toFixed(0));
  }
  process.exit(0);
})();
