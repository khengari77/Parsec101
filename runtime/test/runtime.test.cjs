// The worker's run logic (runtime/worker/runtime.js) against a fake REPL:
// no wasm needed.  node --test runtime/test/runtime.test.cjs
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { ReplDriver } = require('../worker/repl-driver.js');
const { Runtime } = require('../worker/runtime.js');
const guard = require('../worker/guard.js');
const { compileVerdict } = require('../worker/diagnostics.js');
const engine = require('../worker/engine-v1.js');
const { fakeRepl } = require('./fake-repl.cjs');

// The driver's end-of-command marker lines, which the tests leave out.
const notMarker = (/** @type {string} */ l) => !/^:delete p101-[0-9a-f]{16}$/.test(l);

const GOOD = 'module UserParser (parser) where\nimport Text.Parsec\nparser = many1 digit\n';

// The input of each row of a run's document.
const inputs = (/** @type {any} */ r) => JSON.parse(r.json).examples.map((/** @type {any} */ e) => e.input);

function setup() {
  const driver = new ReplDriver();
  const fake = fakeRepl(driver);
  const runtime = new Runtime({ driver, engine, harness: '-- harness', guard, compileVerdict });
  return { driver, runtime, ...fake };
}

/**
 * Waits until the fake has started the harness, so a cancel lands in it.
 * @param {string[]} log
 */
async function harnessStarted(log) {
  while (!log.includes('Harness.main')) await new Promise((r) => { setTimeout(r, 1); });
}

/**
 * @param {any} runtime
 * @param {any} req
 */
async function run(runtime, req) {
  /** @type {(boolean | 'cached')[]} */
  const compiled = [];
  const r = await runtime.run(req, (/** @type {boolean} */ ok, /** @type {boolean | undefined} */ cached) => compiled.push(cached ? 'cached' : ok));
  return { r, compiled };
}

test('a good module compiles, says so first, then runs', async () => {
  const { runtime, log, files } = setup();
  const { r, compiled } = await run(runtime, { runId: 1, source: GOOD, examples: ['12', 'x'] });
  assert.strictEqual(r.phase, 'run');
  assert.deepStrictEqual(inputs(r), ['12', 'x']);
  assert.deepStrictEqual(compiled, [true]);
  assert.deepStrictEqual(log.filter(notMarker), ['import Serve', 'import Harness', 'Serve.serve', 'Harness.main']);
  assert.strictEqual(files['Harness.hs'], '-- harness');
  assert.match(files['Serve.hs'], /^module Serve \(serve\) where$/m);
  for (const k of ['write', 'compile', 'run', 'total']) assert.strictEqual(typeof r.timings[k], 'number', k);
});

test('harness files: options become ex/limit, ex/cap and ex/tokens; unset ones are empty, not left over', () => {
  assert.deepStrictEqual(engine.files({ examples: ['a', 'b'], options: { limit: 0, cap: 50, tokens: true } }, 'N'),
    { 'ex/n': '2', 'ex/0': 'a', 'ex/1': 'b', 'ex/limit': '0', 'ex/cap': '50', 'ex/tokens': '1', 'ex/nonce': 'N' });
  assert.deepStrictEqual(engine.files({ examples: [] }, 'N'),
    { 'ex/n': '0', 'ex/limit': '200', 'ex/cap': '', 'ex/tokens': '', 'ex/nonce': 'N' });
  assert.strictEqual(engine.files({ examples: [], options: { tokens: false } }, 'N')['ex/tokens'], '0');
});

test('a run with fewer test strings removes the ex/<i> files an earlier run left', async () => {
  // MEMFS keeps a file until it is removed: without this, the bytes of the
  // largest run's test strings stay in memory for the worker's life.
  const { runtime, files } = setup();
  await run(runtime, { runId: 1, source: GOOD, examples: ['a', 'b', 'c'] });
  assert.deepStrictEqual([files['ex/0'], files['ex/1'], files['ex/2']], ['a', 'b', 'c']);
  const { r } = await run(runtime, { runId: 2, source: GOOD, examples: ['x'] });
  assert.deepStrictEqual(inputs(r), ['x']);
  assert.deepStrictEqual(Object.keys(files).filter((k) => /^ex\/\d+$/.test(k)), ['ex/0']);
  await run(runtime, { runId: 3, source: GOOD, examples: [] });
  assert.deepStrictEqual(Object.keys(files).filter((k) => /^ex\/\d+$/.test(k)), []);
  for (const k of ['ex/n', 'ex/limit', 'ex/nonce', 'ex/cap', 'ex/tokens', 'ex/cancel', 'UserParser.hs', 'Harness.hs', 'Serve.hs']) assert.ok(k in files, k);
});

test('a lone surrogate is written as U+FFFD, in the source and in test strings', async () => {
  // Emscripten writes a lone surrogate as bytes that aren't UTF-8, and
  // MicroHs then fails the whole run reading the file (hGetContents:
  // surrogate). A pair is a real character and stays.
  const { runtime, files } = setup();
  const source = GOOD + '-- \uD800 \uDC00x \uD83D\uDE00\n';
  const { r } = await run(runtime, { runId: 1, source, examples: ['a\uD800b', '\uDFFF', '\uD83D\uDE00'] });
  assert.strictEqual(r.phase, 'run');
  assert.strictEqual(files['UserParser.hs'], GOOD + '-- \uFFFD \uFFFDx \uD83D\uDE00\n');
  assert.deepStrictEqual([files['ex/0'], files['ex/1'], files['ex/2']], ['a\uFFFDb', '\uFFFD', '\uD83D\uDE00']);
});

test('a result of another harness version is a runtime-error', () => {
  const r = engine.result(['@@BEGINN@@{"version":0,"examples":[]}@@ENDN@@'], 'N');
  assert.strictEqual(r.phase, 'runtime-error');
  assert.strictEqual(engine.result(['@@BEGINN@@{"version":1,"examples":[]}@@ENDN@@'], 'N').phase, 'run');
});

test('test strings reach the harness as written, a lone surrogate apart: empty, spaces, unicode, \'@\' and controls', async () => {
  // The UI compares each row's input with the string it sent
  // (ui/src/trace.rs, decode_run); its strings never hold a lone surrogate.
  const { runtime } = setup();
  const examples = ['', '  12  ', ' ', 'ä€😀\u200b', 'a\uD800b', '@"\\\t\n\u0001', '\uFEFFx'];
  const { r } = await run(runtime, { runId: 1, source: GOOD, examples });
  assert.strictEqual(r.phase, 'run');
  assert.deepStrictEqual(inputs(r), ['', '  12  ', ' ', 'ä€😀\u200b', 'a\uFFFDb', '@"\\\t\n\u0001', '\uFEFFx']);
});

test('the version is read from the head of the trace, without parsing all of it', () => {
  // The client decodes the trace anyway; parsing it here too cost a second
  // pass over megabytes of JSON.
  const parse = JSON.parse;
  JSON.parse = () => { throw new Error('JSON.parse called'); };
  try {
    const ok = engine.result(['@@BEGINN@@{"version":1,"phase":"run","examples":[]}@@ENDN@@'], 'N');
    assert.deepStrictEqual(ok, { phase: 'run', json: '{"version":1,"phase":"run","examples":[]}' });
    const old = engine.result(['@@BEGINN@@{"version":0,"examples":[]}@@ENDN@@'], 'N');
    assert.strictEqual(old.phase, 'runtime-error');
    assert.strictEqual(old.phase === 'runtime-error' && old.message, 'the harness printed JSON of another version');
    for (const bad of ['[]', 'not json', '{"examples":[],"version":1}', '{"version":"1"}', '{"version":12,']) {
      const r = engine.result(['@@BEGINN@@' + bad + '@@ENDN@@'], 'N');
      assert.strictEqual(r.phase, 'runtime-error', bad);
    }
    assert.strictEqual(engine.result(['@@BEGINN@@{"version":10}@@ENDN@@'], 'N').phase, 'runtime-error');
  } finally {
    JSON.parse = parse;
  }
});

test('an examples-only edit skips the import and says the module was already compiled', async () => {
  const { runtime, log } = setup();
  await run(runtime, { runId: 1, source: GOOD, examples: ['1'] });
  log.length = 0;
  const { r, compiled } = await run(runtime, { runId: 2, source: GOOD, examples: ['2'] });
  assert.strictEqual(r.phase, 'run');
  assert.deepStrictEqual(compiled, ['cached']);
  assert.deepStrictEqual(log.filter(notMarker), ['Harness.main']);
});

test('an examples-only edit types one request line, not an expression to compile', async () => {
  // The REPL compiles each expression it is given, 1 to 3 s even for one
  // that only calls Harness.main; the serve loop runs the harness for a
  // line it reads itself.
  const { runtime, driver } = setup();
  await run(runtime, { runId: 1, source: GOOD, examples: ['1'] });
  /** @type {string[]} */
  const typed = [];
  const type = driver.type.bind(driver);
  driver.type = (/** @type {string} */ t) => { typed.push(t); type(t); };
  for (const [i, ex] of [['2'], ['3', '4']].entries()) {
    typed.length = 0;
    const { r } = await run(runtime, { runId: 2 + i, source: GOOD, examples: ex });
    assert.strictEqual(r.phase, 'run');
    assert.deepStrictEqual(inputs(r), ex);
    assert.strictEqual(typed.length, 1, JSON.stringify(typed));
    assert.match(typed[0], /^r[0-9a-f]{16}\n:delete p101-[0-9a-f]{16}\n$/);
  }
});

test('a cancel while the serve loop is typed answers at once, and the next run uses the loop', async () => {
  const { runtime, driver, log, control } = setup();
  await run(runtime, { runId: 1, source: GOOD, examples: ['1'] });
  // The loop's compile goes on until the test ends it, so the answer must
  // come before READY, not after it.
  control.holdReady = true;
  const open = driver.open.bind(driver);
  // The cancel comes on a later tick, as a worker message would.
  driver.open = (/** @type {string} */ l) => { const p = open(l); setTimeout(() => runtime.cancel(2), 1); return p; };
  const answer = run(runtime, { runId: 2, source: GOOD + '-- edit\n', examples: ['2'] });
  const first = await Promise.race([answer, new Promise((r) => { setTimeout(r, 500, null); })]);
  assert.ok(first, 'answered while the loop still compiles');
  assert.strictEqual(first.r.phase, 'cancelled');
  assert.ok(control.releaseReady, 'the loop had not printed READY');
  control.holdReady = false;
  control.releaseReady();
  driver.open = open;
  log.length = 0;
  const next = await run(runtime, { runId: 3, source: GOOD + '-- edit\n', examples: ['3'] });
  assert.strictEqual(next.r.phase, 'run');
  assert.deepStrictEqual(inputs(next.r), ['3']);
  assert.deepStrictEqual(next.compiled, ['cached']);
  assert.deepStrictEqual(log.filter(notMarker), ['Harness.main']);
});

test('a serve loop that ended is started again, and the run still answers', async () => {
  // DIE ends the loop after each request, as an interrupt that got past its
  // catch would: the REPL then reads the next request line itself.
  const { runtime, log } = setup();
  const die = GOOD + '-- DIE\n';
  await run(runtime, { runId: 1, source: die, examples: ['1'] });
  log.length = 0;
  const { r, compiled } = await run(runtime, { runId: 2, source: die, examples: ['2'] });
  assert.strictEqual(r.phase, 'run');
  assert.deepStrictEqual(inputs(r), ['2']);
  assert.deepStrictEqual(compiled, ['cached']);
  const seen = log.filter(notMarker);
  assert.match(seen[0], /^r[0-9a-f]{16}$/, 'the REPL read the request');
  assert.deepStrictEqual(seen.slice(1), ['', 'Serve.serve', 'Harness.main']);
});

for (const [how, typed] of /** @type {const} */ ([['before-done', 'r'], ['mid-request', 'the rest of a request']])) {
  test('a serve loop that ends ' + how + ' is started again, and the run still answers', async () => {
    // Only the REPL's echo of the marker typed after the request says the
    // loop ended: it had read the request line (or the start of it), and an
    // exception line is printed for the user's code too.
    const { runtime, log, control } = setup();
    await run(runtime, { runId: 1, source: GOOD, examples: ['1'] });
    log.length = 0;
    control.die = how;
    const answer = run(runtime, { runId: 2, source: GOOD, examples: ['2'] });
    const got = await Promise.race([answer, new Promise((r) => { setTimeout(r, 2000, null); })]);
    assert.ok(got, 'answered');
    assert.strictEqual(got.r.phase, 'run');
    assert.deepStrictEqual(JSON.parse(got.r.json).examples, [{ input: '2' }]);
    assert.deepStrictEqual(got.compiled, ['cached']);
    const seen = log.filter(notMarker);
    if (how === 'before-done') assert.deepStrictEqual(seen, ['Harness.main', '', 'Serve.serve', 'Harness.main']);
    else {
      assert.match(seen[0], /^[0-9a-f]{12}$/, typed);
      assert.deepStrictEqual(seen.slice(1), ['', 'Serve.serve', 'Harness.main']);
    }
    log.length = 0;
    const next = await run(runtime, { runId: 3, source: GOOD, examples: ['3'] });
    assert.strictEqual(next.r.phase, 'run');
    assert.deepStrictEqual(log.filter(notMarker), ['Harness.main']);
  });
}

test('a serve loop that fails to start is a runtime error, and the next run imports again', async () => {
  const { runtime, log } = setup();
  const { r, compiled } = await run(runtime, { runId: 1, source: GOOD + '-- FAILSERVE\n', examples: ['1'] });
  assert.strictEqual(r.phase, 'runtime-error');
  assert.strictEqual(r.message, 'serve failed');
  assert.deepStrictEqual(compiled, [true]);
  log.length = 0;
  const next = await run(runtime, { runId: 2, source: GOOD, examples: ['2'] });
  assert.strictEqual(next.r.phase, 'run');
  assert.deepStrictEqual(log.filter(notMarker), ['import Harness', 'Serve.serve', 'Harness.main']);
});

test('the harness is written again on every run, in case the user\'s code overwrote it', async () => {
  const { runtime, files } = setup();
  await run(runtime, { runId: 1, source: GOOD, examples: [] });
  files['Harness.hs'] = 'overwritten';
  await run(runtime, { runId: 2, source: GOOD, examples: [] });
  assert.strictEqual(files['Harness.hs'], '-- harness');
});

test('each command ends with its own marker, which is never written to a file', async () => {
  const { runtime, log, files } = setup();
  await run(runtime, { runId: 1, source: GOOD, examples: ['1'] });
  await run(runtime, { runId: 2, source: GOOD + '-- edit\n', examples: ['1'] });
  // Serve's import, the two of Harness, and the stop of the first module's
  // serve loop.
  const markers = log.filter((l) => !notMarker(l));
  assert.strictEqual(markers.length, 4);
  assert.strictEqual(new Set(markers).size, 4, 'no marker is used twice');
  for (const m of markers) assert.ok(!Object.values(files).some((d) => d.includes(m.slice(9))), m);
});

test('output from the user\'s code that looks like a marker, an exception or a result does not end the command', async () => {
  const { runtime } = setup();
  // SPOOF prints, on stderr as Debug.Trace does, the old fixed marker, a
  // guessed marker, an exception line and a fatal-looking line.
  const { r } = await run(runtime, { runId: 1, source: GOOD + '-- SPOOF\n', examples: ['12'] });
  assert.strictEqual(r.phase, 'run');
  assert.deepStrictEqual(inputs(r), ['12']);
  const next = await run(runtime, { runId: 2, source: GOOD, examples: ['3'] });
  assert.strictEqual(next.r.phase, 'run', 'the REPL and the driver are still in step');
  assert.deepStrictEqual(inputs(next.r), ['3']);
});

test('an exception line on stderr does not turn the cancel off', async () => {
  const { runtime, log } = setup();
  const p = runtime.run({ runId: 1, source: GOOD + '-- SPOOF SLOW\n', examples: ['1'] });
  await harnessStarted(log);
  assert.strictEqual(runtime.cancel(1), true);
  const r = await p;
  assert.strictEqual(r.phase, 'cancelled');
  assert.strictEqual(log.filter((l) => l === '^C').length, 1, 'the Ctrl-C was sent');
});

test('a runtime error takes the REPL\'s exception, not one the user\'s code printed before it', async () => {
  const { runtime } = setup();
  const { r } = await run(runtime, { runId: 1, source: GOOD + '-- SPOOF THROW\n', examples: ['1'] });
  assert.strictEqual(r.phase, 'runtime-error');
  assert.strictEqual(r.message, 'error: "./UserParser.hs",6:10: boom');
});

test('a compile error gives diagnostics and compiled(false), and the next good module recompiles', async () => {
  const { runtime, log } = setup();
  const bad = await run(runtime, { runId: 1, source: GOOD + 'BROKEN\n', examples: ['1'] });
  assert.strictEqual(bad.r.phase, 'compile');
  assert.deepStrictEqual(bad.compiled, [false]);
  assert.deepStrictEqual(bad.r.diagnostics, [{ line: 3, column: 1, message: 'syntax\n    found:    ;' }]);
  // The same broken module again compiles again (MicroHs gives the error).
  const again = await run(runtime, { runId: 2, source: GOOD + 'BROKEN\n', examples: ['2'] });
  assert.deepStrictEqual(again.compiled, [false]);
  const good = await run(runtime, { runId: 3, source: GOOD, examples: ['3'] });
  assert.strictEqual(good.r.phase, 'run');
  assert.deepStrictEqual(good.compiled, [true]);
  assert.strictEqual(log.filter((l) => l === 'import Serve').length, 1, 'Serve is imported once');
});

test('a parser that throws while the harness prints is a runtime error with its message', async () => {
  const { runtime } = setup();
  const { r } = await run(runtime, { runId: 1, source: GOOD + '-- THROW\n', examples: ['1'] });
  assert.strictEqual(r.phase, 'runtime-error');
  assert.strictEqual(r.message, 'error: "./UserParser.hs",6:10: boom');
});

test('the guard refuses before anything is typed or written', async () => {
  const { runtime, log, files } = setup();
  const { r, compiled } = await run(runtime, { runId: 1, source: GOOD + 'x = unsafePerformIO getLine\n', examples: ['1'] });
  assert.strictEqual(r.phase, 'rejected');
  assert.strictEqual(r.diagnostics[0].line, 4);
  assert.deepStrictEqual(compiled, []);
  assert.deepStrictEqual(log, []);
  assert.deepStrictEqual(files, {});
});

test('cancel of a running harness sends one Ctrl-C, answers cancelled, and a new module imports', async () => {
  const { runtime, log } = setup();
  const slow = GOOD + '-- SLOW\n';
  const p = runtime.run({ runId: 1, source: slow, examples: ['1'] });
  await harnessStarted(log);
  assert.strictEqual(runtime.cancel(2), false, 'another run id is ignored');
  assert.strictEqual(runtime.cancel(1), true);
  assert.strictEqual(runtime.cancel(1), false, 'a second cancel does nothing');
  const r = await p;
  assert.strictEqual(r.phase, 'cancelled');
  assert.strictEqual(log.filter((l) => l === '^C').length, 1);
  log.length = 0;
  const { r: next, compiled } = await run(runtime, { runId: 2, source: GOOD, examples: ['5'] });
  assert.strictEqual(next.phase, 'run');
  assert.deepStrictEqual(compiled, [true]);
  assert.deepStrictEqual(log.filter(notMarker), ['stop', 'import Harness', 'Serve.serve', 'Harness.main']);
});

test('after a cancel the same module runs new test strings without importing again', async () => {
  // Ctrl-C goes only to the harness, never to the import, so the module the
  // REPL holds is known: a cancel during the harness or during the import
  // leaves it compiled.
  for (const at of ['harness', 'import']) {
    const { runtime, log } = setup();
    const slow = GOOD + '-- SLOW\n';
    const p = runtime.run({ runId: 1, source: slow, examples: ['1'] });
    if (at === 'harness') await harnessStarted(log);
    assert.strictEqual(runtime.cancel(1), true);
    assert.strictEqual((await p).phase, 'cancelled');
    log.length = 0;
    // The fake's SLOW harness runs until it is interrupted: cancel it once
    // it has started, and look at what was typed.
    /** @type {(boolean | 'cached')[]} */
    const compiled = [];
    const next = runtime.run({ runId: 2, source: slow, examples: ['5'] }, (/** @type {boolean} */ ok, /** @type {boolean | undefined} */ cached) => compiled.push(cached ? 'cached' : ok));
    await harnessStarted(log);
    runtime.cancel(2);
    assert.strictEqual((await next).phase, 'cancelled', at);
    assert.deepStrictEqual(compiled, ['cached'], at);
    // A cancel during the import comes before the serve loop is typed.
    assert.deepStrictEqual(log.filter(notMarker).filter((l) => l !== '^C' && l !== 'Serve.serve'), ['Harness.main'], at);
  }
});

test('a cancel that comes before the harness starts sends no Ctrl-C into the compile', async () => {
  const { runtime, log } = setup();
  const p = runtime.run({ runId: 1, source: GOOD + '-- SLOW\n', examples: ['1'] });
  // Cancel at once: the import is still running.
  assert.strictEqual(runtime.cancel(1), true);
  const r = await p;
  assert.strictEqual(r.phase, 'cancelled');
  assert.ok(!log.includes('^C'), log.join(','));
  assert.ok(!log.includes('Harness.main'), 'the harness is never started');
});

test('a compile that a cancel catches still says it compiled, so the client counts it for recycling', async () => {
  // The import runs to the end whatever the cancel; the REPL has grown by
  // a module either way.
  const { runtime } = setup();
  /** @type {boolean[]} */
  const compiled = [];
  const p = runtime.run({ runId: 1, source: GOOD + '-- SLOW\n', examples: ['1'] }, (/** @type {boolean} */ ok) => compiled.push(ok));
  assert.strictEqual(runtime.cancel(1), true);
  const r = await p;
  assert.strictEqual(r.phase, 'cancelled');
  assert.deepStrictEqual(compiled, [true]);
});

test('a cancel during a compile that fails still answers with the diagnostics', async () => {
  // The client has heard compiled(false) and won't run the module again, so
  // a bare cancelled would leave the user with no errors to look at.
  const { runtime } = setup();
  /** @type {boolean[]} */
  const compiled = [];
  const p = runtime.run({ runId: 1, source: GOOD + 'BROKEN\n', examples: ['1'] }, (/** @type {boolean} */ ok) => compiled.push(ok));
  assert.strictEqual(runtime.cancel(1), true);
  const r = await p;
  assert.strictEqual(r.phase, 'compile');
  assert.deepStrictEqual(r.diagnostics, [{ line: 3, column: 1, message: 'syntax\n    found:    ;' }]);
  assert.deepStrictEqual(compiled, [false]);
});

test('no line typed into the REPL carries the nonce', async () => {
  // MicroHs's REPL appends every line it reads to ~/.mhsi before running
  // it, so a nonce typed there could be read back by IO that got past the
  // guard, and used to mark a forged result (#32).
  const { runtime, driver } = setup();
  /** @type {string[]} */
  const typed = [];
  const type = driver.type.bind(driver);
  driver.type = (/** @type {string} */ t) => { typed.push(t); type(t); };
  // The harness empties ex/nonce once read, so keep it as it is written.
  let nonce = '';
  const writeFiles = driver.writeFiles.bind(driver);
  driver.writeFiles = (/** @type {Record<string, string>} */ fs) => { if ('ex/nonce' in fs) nonce = fs['ex/nonce']; writeFiles(fs); };
  for (const runId of [1, 2]) {
    const { r } = await run(runtime, { runId, source: GOOD, examples: ['1'] });
    assert.strictEqual(r.phase, 'run');
    assert.match(nonce, /^[0-9a-f]{16}$/);
    for (const l of typed) assert.ok(!l.includes(nonce), l);
  }
  assert.ok(typed.some((l) => l.includes('Serve.serve')), JSON.stringify(typed));
});

test('the harness output given to the engine leaves out the start line', async () => {
  const { runtime } = setup();
  const { r } = await run(runtime, { runId: 1, source: GOOD + '-- THROW\n', examples: ['1'] });
  assert.strictEqual(r.phase, 'runtime-error');
  assert.ok(!r.output.some((/** @type {string} */ l) => l.startsWith('@@RUN')), JSON.stringify(r.output));
});

test('cancel between the compile and the run answers cancelled without running the harness', async () => {
  const { runtime, log } = setup();
  const p = runtime.run({ runId: 1, source: GOOD, examples: ['1'] }, () => { runtime.cancel(1); });
  const r = await p;
  assert.strictEqual(r.phase, 'cancelled');
  assert.ok(!log.includes('Harness.main'));
  assert.ok(!log.includes('^C'), 'no interrupt is sent while nothing runs');
});

test('cancel with nothing running is ignored and sends no interrupt', async () => {
  const { runtime, driver, log } = setup();
  assert.strictEqual(runtime.cancel(1), false);
  assert.strictEqual(driver.interrupt(), false);
  assert.deepStrictEqual(log, []);
});

test('the driver refuses a second command while one runs', async () => {
  const { driver } = setup();
  const p = driver.command('import Harness');
  await assert.rejects(driver.command('Harness.main'), /already running/);
  await p;
});
