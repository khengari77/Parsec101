// Load the web build in Node (same V8 as Chrome) and drive it with MhsSession.
// Usage: node node-run.cjs BUILD_DIR GRAMMAR_DIR [HEAP]
const fs = require('fs'), vm = require('vm'), path = require('path');
const { MhsSession, DriverSession } = require('./mhs-session.js');

async function boot(buildDir, heap, mode = 'repl') {
  const s = mode === 'driver' ? new DriverSession() : new MhsSession();
  const t0 = performance.now();
  // Only what emscripten's glue needs: with node:child_process, its system()
  // would run a shell command for a module with {-# LANGUAGE CPP #-}.
  /** @type {any} */ (globalThis).require = (/** @type {string} */ name) => {
    if (name === 'node:fs' || name === 'node:crypto') return require(name);
    throw new Error('node-run.cjs does not give the MicroHs runtime ' + name);
  };
  globalThis.__dirname = buildDir;
  globalThis.__filename = path.join(buildDir, 'mhs-embed.js');
  globalThis.Module = Object.assign({ arguments: ['+RTS', '-H' + heap, '-RTS'],
    locateFile: (f) => path.join(buildDir, f) }, s.moduleOptions());
  vm.runInThisContext(fs.readFileSync(globalThis.__filename, 'utf8'), { filename: 'mhs-embed.js' });
  s.attach(globalThis.Module);
  await s.ready();
  return { s, boot: performance.now() - t0 };
}

module.exports = { boot };

if (require.main === module) (async () => {
  const [buildDir, gdir, heap = '32M', mode = 'repl'] = process.argv.slice(2);
  const here = path.join(__dirname, '..');
  const { s, boot: bt } = await boot(buildDir, heap, mode);
  console.log('boot ms', bt.toFixed(0));
  const source = fs.readFileSync(path.join(gdir, 'UserParser.hs'), 'utf8');
  const harness = fs.readFileSync(path.join(here, 'hs/Harness.hs'), 'utf8');
  const examples = JSON.parse(fs.readFileSync(path.join(gdir, 'examples.json'), 'utf8'));
  let r = await s.run({ source, harness, examples });
  console.log('first', JSON.stringify(r.timings), r.phase, (r.json || '').slice(0, 300));
  for (let i = 0; i < 3; i++) {
    r = await s.run({ source: source + '\n-- edit ' + i + '\n', examples });
    console.log('warm', JSON.stringify(r.timings), r.phase);
  }
  r = await s.run({ source, examples });
  console.log('same', JSON.stringify(r.timings), r.phase);
  r = await s.run({ source: source + '\nbroken = (\n', examples });
  console.log('error', JSON.stringify(r.timings), r.phase, JSON.stringify(r.diagnostics).slice(0, 400));
  r = await s.run({ source, examples });
  console.log('recover', JSON.stringify(r.timings), r.phase, (r.json || '').slice(0, 100));
  process.exit(0);
})();
