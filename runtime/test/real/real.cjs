// The runtime on the real MicroHs web build, in Node (the same V8 as Chrome).
// Needs the build, so it isn't a *.test.cjs: CI runs it in the MicroHs job.
//
//   node runtime/test/real/real.cjs BUILD_DIR [SMOKE_DIR]
//
// SMOKE_DIR is the output of spike/scripts/smoke-native.sh; with it, each
// grammar's JSON must equal what GHC printed for the same harness.
// The last check makes the runtime crash (stack overflow), so it runs last.
'use strict';
const fs = require('fs');
const path = require('path');
const { spawnSync } = require('child_process');
const { boot } = require('../../node/host.cjs');

const root = path.join(__dirname, '..', '..', '..');
const grammars = path.join(root, 'spike', 'grammars');
const runaway = path.join(root, 'spike', 'bench', 'runaway');
const head = 'module UserParser (parser) where\n\nimport Text.Parsec\n\n';
// How long a cancelled run may take to answer. A cancel that comes while the
// REPL compiles waits for the compile (Ctrl-C there would end the REPL), so
// this covers a compile that ends (one that loops is checked at the end); runaway code stops in
// milliseconds (RUNAWAY_MS).
const GRACE_MS = 1500;
const RUNAWAY_MS = 250;

let failed = 0;
/**
 * @param {string} name
 * @param {boolean} ok
 * @param {unknown} [detail]
 */
function check(name, ok, detail) {
  console.log((ok ? 'ok   ' : 'FAIL ') + name + (ok ? '' : ': ' + JSON.stringify(detail).slice(0, 400)));
  if (!ok) failed++;
}
/** @param {number} ms */
const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });

// A stack overflow, in its own process because the crash ends it, and with a
// 64K stack so it comes quickly (past -K4M it takes minutes).
async function smallStack(/** @type {string} */ buildDir) {
  const h = await boot({ build: buildDir, heap: '32M', stack: '64K' });
  h.crash.then((c) => { console.log('CRASH ' + c.kind); process.exit(0); });
  await h.runtime.run({ runId: 1, source: head + 'parser :: Parsec String () Int\nparser = return (foldr (+) 0 [1 .. 100000])\n', examples: ['x'] });
  console.log('NO CRASH');
  process.exit(0);
}

// A compile that never ends, in its own process because nothing but ending
// the process stops it: MicroHs's instance resolution has no depth limit
// (GHC stops at 200), and the worker sends Ctrl-C only to the user's code.
// So the UI terminates the worker of a long compile it no longer needs
// (ui/src/supersede.rs). If this ever prints ANSWERED, MicroHs gained a
// limit and that rule can go.
async function loopingCompile(/** @type {string} */ buildDir) {
  const h = await boot({ build: buildDir, heap: '32M', stack: '4M' });
  h.crash.then((c) => { console.log('CRASH ' + c.kind); process.exit(0); });
  const src = head + 'class C a where c :: a -> ()\ninstance C [[a]] => C [a] where c _ = ()\n\nparser :: Parsec String () ()\nparser = return (c [()])\n';
  /** @type {unknown} */
  let answer = null;
  h.runtime.run({ runId: 1, source: src, examples: ['x'] }).then((r) => { answer = r; });
  await sleep(500);
  h.runtime.cancel(1);
  await sleep(LOOP_WAIT_MS);
  console.log(answer ? 'ANSWERED ' + JSON.stringify(answer).slice(0, 300) : 'STILL COMPILING');
  process.exit(0);
}
const LOOP_WAIT_MS = 6000;

// Faults in the serve loop's own code, in its own process because it needs
// another harness (FaultHarness.hs): a cancel's Ctrl-C is sent, and then the
// harness throws, before the interrupt lands, an async exception that isn't
// the interrupt, or one whose message throws. The loop must still take that
// interrupt inside the request, so the runs after it answer, and the loop
// isn't started again. No code that passes the guard can throw these.
async function serveFaults(/** @type {string} */ buildDir) {
  const f = await faultHost(buildDir, 'FAULTS');
  /** @type {unknown[]} */
  const bad = [];
  for (const fault of ['async', 'bad-message']) {
    const r = await f.run(fault);
    if (r.phase !== 'runtime-error') { bad.push([fault, r]); break; }
    const after = [];
    for (let i = 0; i < 3; i++) after.push((await f.run('ok')).phase);
    if (after.some((p) => p !== 'run')) { bad.push([fault, 'then', after]); break; }
  }
  if (f.opens() !== 1) bad.push('the serve loop was started ' + f.opens() + ' times');
  console.log(bad.length ? 'FAULTS ' + JSON.stringify(bad) : 'FAULTS OK');
  process.exit(0);
}

// The serve loop's mask, in its own process for the same harness. MicroHs
// doesn't raise a Ctrl-C where it finds it: at the end of a time slice it
// spawns a thread that throws UserInterrupt to the main thread, and that
// stays pending until the main thread takes it, at its own next slice end
// or as soon as anything unmasks, such as the end of every catch handler,
// which sets back the masking state the catch began with (T_CATCHR,
// primSetMaskingState -> check_thrown). Here it is pending for about
// 200,000 reductions. If the harness throws in that time, the catch of the
// loop's first stage takes it, and without the mask its handler's unmask
// raises the interrupt outside every catch: the loop ends, and the run
// after it starts it again. With the mask the handler ends masked, and the
// interrupt is taken at the next stage's restore, inside its catch.
//
// A request "at <how> n" counts n reductions from the start of the time
// slice in which Ctrl-C was sent, then throws; "landing" counts the same
// way until the interrupt lands (FaultHarness.hs). The throws are spread
// over that time, so each comes before the interrupt lands: it is reported
// if it came before the interrupt was found, and otherwise the interrupt
// is taken before the report. Every one must give a runtime error with the
// loop started only once, and a third at least must be unreported, or the
// interrupt was never pending when the harness threw and this tests
// nothing: with restore = id those are the ones that end the loop.
async function serveMask(/** @type {string} */ buildDir) {
  const f = await faultHost(buildDir, 'MASK');
  /** @type {unknown[]} */
  const bad = [];
  const l = await f.run('landing');
  const m = /^@@LANDED (\d+) user interrupt@@$/.exec(f.lines.find((s) => s.startsWith('@@LANDED')) || '');
  const landing = m ? Number(m[1]) : 0;
  if (!(landing > 0) || l.phase !== 'runtime-error') bad.push(['landing', l]);
  const POINTS = 30;
  /** @type {Record<string, number>} */
  const unreported = {};
  for (const how of ['async', 'bad-message']) {
    if (bad.length) break;
    unreported[how] = 0;
    for (let i = 0; i < POINTS; i++) {
      const n = Math.floor(landing * i / POINTS);
      const r = await f.run('at ' + how + ' ' + n);
      if (!r.output || !r.output.some((/** @type {string} */ s) => s.startsWith('*** Exception: '))) unreported[how]++;
      if (r.phase !== 'runtime-error' || f.opens() !== 1) { bad.push([how, n, r.phase, r.message, 'started ' + f.opens() + ' times']); break; }
    }
    if (!bad.length && unreported[how] < POINTS / 3) bad.push([how, 'only ' + unreported[how] + ' throws came after the interrupt was found']);
  }
  const after = [];
  for (let i = 0; i < 3; i++) after.push((await f.run('ok')).phase);
  if (after.some((p) => p !== 'run')) bad.push(['then', after]);
  if (f.opens() !== 1) bad.push('the serve loop was started ' + f.opens() + ' times');
  console.log(bad.length ? 'MASK ' + JSON.stringify(bad) : `MASK OK: the interrupt landed ${landing} reductions in; of ${POINTS} throws of each kind before that, ${JSON.stringify(unreported)} came after it was found`);
  process.exit(0);
}

// The runtime on FaultHarness.hs, with Ctrl-C sent as the runtime's cancel
// does (fire), at the moment the harness asks (@@ARM@@).
async function faultHost(/** @type {string} */ buildDir, /** @type {string} */ tag) {
  const h = await boot({ build: buildDir, heap: '32M', stack: '4M', harness: path.join(__dirname, 'FaultHarness.hs') });
  h.crash.then((c) => { console.log(tag + ' crash ' + JSON.stringify(c)); process.exit(0); });
  const d = h.driver;
  /** @type {string[]} */
  const lines = [];
  const onLine = d.onLine.bind(d);
  d.onLine = (/** @type {string} */ s, /** @type {boolean} */ err) => {
    if (!err && s === '@@ARM@@') { d.writeFiles({ 'ex/cancel': '1' }); d.interrupt(); }
    if (!err) lines.push(s);
    onLine(s, err);
  };
  let opens = 0;
  const open = d.open.bind(d);
  d.open = (/** @type {string} */ l) => { opens++; return open(l); };
  const source = head + 'parser :: Parsec String () Int\nparser = return 0\n';
  let id = 0;
  // A run that doesn't answer ends the test: the next one must not start
  // while it runs (the worker runs one at a time; this calls the runtime
  // itself).
  const run = (/** @type {string} */ how) => Promise.race([
    h.runtime.run({ runId: ++id, source, examples: [how] }),
    sleep(30000).then(() => { console.log(tag + ' no answer in 30 s to ' + JSON.stringify(how)); process.exit(0); }),
  ]);
  return { run, lines, opens: () => opens };
}

if (process.argv[2] === '--small-stack') smallStack(process.argv[3]);
else if (process.argv[2] === '--looping-compile') loopingCompile(process.argv[3]);
else if (process.argv[2] === '--serve-faults') serveFaults(process.argv[3]);
else if (process.argv[2] === '--serve-mask') serveMask(process.argv[3]);
else (async () => {
  const [buildDir, smokeDir] = process.argv.slice(2);
  if (!buildDir) { console.error('usage: node runtime/test/real/real.cjs BUILD_DIR [SMOKE_DIR]'); process.exit(2); }
  const h = await boot({ build: buildDir, heap: '32M', stack: '4M' });
  /** @type {{ kind: string, reason: string } | null} */
  let crashed = null;
  // An unexpected crash ends the test at once, with what the REPL printed
  // last; otherwise the pending run would never answer.
  h.crash.then((c) => {
    crashed = c;
    console.log('FAIL unexpected crash: ' + JSON.stringify(c) + '\n  last lines: ' + JSON.stringify(h.driver.lines.slice(-10)));
    process.exit(1);
  });
  const rt = h.runtime;
  let id = 0;
  /**
   * @param {string} source
   * @param {string[]} examples
   * @param {Record<string, unknown>} [options]
   */
  const run = (source, examples, options) => rt.run({ runId: ++id, source, examples, options });
  console.log(`booted in ${Math.round(h.bootMs)} ms, wasm memory ${h.memoryBytes} bytes`);
  check('memory is reported', h.memoryBytes > 400e6 && h.memoryBytes < 512 * 1024 * 1024, h.memoryBytes);

  // Each grammar: runs, and equals GHC when the smoke output is given.
  for (const g of ['date', 'json', 'expr']) {
    const src = fs.readFileSync(path.join(grammars, g, 'UserParser.hs'), 'utf8');
    const examples = JSON.parse(fs.readFileSync(path.join(grammars, g, 'examples.json'), 'utf8'));
    const r = await run(src, examples);
    check(g + ' runs', r.phase === 'run', r);
    if (smokeDir && r.phase === 'run') {
      const ghc = fs.readFileSync(path.join(smokeDir, g, 'ghc.out'), 'utf8').trim();
      // The smoke test prints the harness line with empty markers.
      const want = ghc.replace(/^@@BEGIN@@/, '').replace(/@@END@@$/, '');
      check(g + ' equals GHC', r.json === want, { got: r.json.slice(0, 200), want: want.slice(0, 200) });
    }
  }

  // Compile errors as diagnostics at the right place.
  const syntax = await run(head + 'parser = (\n', ['1']);
  check('syntax error -> compile, line 6', syntax.phase === 'compile' && syntax.diagnostics[0].line === 6 && /^syntax/.test(syntax.diagnostics[0].message), syntax);
  const type = await run(head + 'parser :: Parsec String () Int\nparser = many1 digit\n', ['1']);
  check('type error -> compile, line 6 column 10', type.phase === 'compile' && type.diagnostics[0].line === 6 && type.diagnostics[0].column === 10, type);
  const missing = await run(head + 'import Nowhere.At.All\nparser = many1 digit\n', ['1']);
  // The guard allows only the modules it knows, so an unknown one never gets
  // as far as the compiler.
  check('missing module -> rejected at its name', missing.phase === 'rejected' && missing.diagnostics.length === 1 && missing.diagnostics[0].line === 5 && missing.diagnostics[0].column === 8 && /^importing `Nowhere\.At\.All`/.test(missing.diagnostics[0].message), missing);
  // A parser that throws: the example's row says so, with the message, and
  // the other examples keep theirs.
  /** @param {any} r @returns {any[]} */
  const rows = (r) => (r.phase === 'run' ? JSON.parse(r.json).examples : []);
  const boom = await run(head + 'parser :: Parsec String () Int\nparser = error "boom"\n', ['1']);
  const bj = rows(boom);
  check('error -> an exception row with the message', bj.length === 1 && bj[0].status === 'exception' && /boom$/.test(bj[0].exception), boom);
  const manyEmpty = await run(fs.readFileSync(path.join(runaway, 'ManyEmpty.hs'), 'utf8'), ['x']);
  const mj = rows(manyEmpty);
  check('many on an empty parser -> an exception row', mj.length === 1 && mj[0].status === 'exception' && /many/.test(mj[0].exception), manyEmpty);
  const mixed = await run(head + 'parser :: Parsec String () Int\nparser = do\n  c <- anyChar <?> "c"\n  if c == \'!\' then error "bang" else return ((\\n -> if n == 63 then error "lazy" else n) (fromEnum c))\n', ['a', '!', '?', 'b']);
  const xj = rows(mixed);
  check('one example throws, the others keep their rows', xj.length === 4 && xj[0].status === 'ok' && xj[0].value === '97' && xj[3].status === 'ok' && xj[3].value === '98', mixed);
  check('  the throw in the parse is an exception row', xj.length === 4 && xj[1].status === 'exception' && /bang$/.test(xj[1].exception) && xj[1].value === null && xj[1].error === null, xj[1] || mixed);
  check('  a throw in show keeps the trace', xj.length === 4 && xj[2].status === 'exception' && /lazy$/.test(xj[2].exception) && xj[2].consumed === 1 && xj[2].attempts.length > 0, xj[2] || mixed);
  const unsafe = await run(head + 'import System.IO.Unsafe (unsafePerformIO)\nparser = unsafePerformIO getLine `seq` digit\n', ['1']);
  check('unsafePerformIO -> rejected', unsafe.phase === 'rejected' && unsafe.diagnostics.length === 3 && unsafe.diagnostics[0].column === 8, unsafe);

  // UTF-8 out: a raw Arabic label in an error message, and emoji in a value.
  const label = await run(head + 'parser :: Parsec String () String\nparser = many1 digit <?> "رقم"\n', ['x', '😀']);
  const lj = label.phase === 'run' ? JSON.parse(label.json) : null;
  check('a raw Arabic label reaches the JSON as UTF-8', lj && lj.examples[0].error.rendered.includes('expecting رقم'), label);
  const emoji = await run(head + 'parser :: Parsec String () String\nparser = many1 anyChar\n', ['😀 سلام']);
  const ej = emoji.phase === 'run' ? JSON.parse(emoji.json) : null;
  check('emoji and Arabic input come back in show', ej && ej.examples[0].value === JSON.stringify('😀 سلام').replace(/[^\x20-\x7e]/gu, (c) => '\\' + c.codePointAt(0)), emoji);

  // Deep recursion: foldr over 100,000 Ints overflowed the stack in Phase 0
  // and killed the worker. With -K4M it runs, as GHC does, up to 1,000,000
  // (the sum wraps: Int is 32 bits in the browser, #17).
  const deep = await run(head + 'parser :: Parsec String () Int\nparser = return (foldr (+) 0 [1 .. 1000000])\n', ['x']);
  check('foldr over 1,000,000 Ints runs with -K4M', deep.phase === 'run' && JSON.parse(deep.json).examples[0].value === '1784293664', deep);

  // Cancel: a reference result, then cancels at many moments of a run, and
  // after each the same request must give the reference again.
  const good = head + 'parser :: Parsec String () [Int]\nparser = map (read . (: [])) <$> many1 digit\n';
  const ref = await run(good, ['123', 'x']);
  check('reference run', ref.phase === 'run', ref);
  for (const delay of [0, 5, 20, 60, 120, 200, 300, 450, 700]) {
    const p = run(good + '-- edit ' + delay + '\n', ['123', 'x']);
    const myId = id;
    await sleep(delay);
    const t0 = performance.now();
    rt.cancel(myId);
    const r = await p;
    const ms = performance.now() - t0;
    check(`cancel at ${delay} ms answers within the grace (${Math.round(ms)} ms, ${r.phase})`, (r.phase === 'cancelled' || r.phase === 'run') && ms < GRACE_MS, r);
    const after = await run(good, ['123', 'x']);
    check(`  then the same request gives the reference`, after.phase === 'run' && after.json === ref.json, after);
  }

  // Runaways: cancel each once it is running the user's code; it must stop
  // quickly and the worker must still work. The clock starts only once the
  // harness has started (its @@RUN line), since a cancel during the compile
  // waits for the compile, which takes longer on a loaded machine.
  for (const name of ['Spin', 'Hog', 'LeftRecursion']) {
    const p = run(fs.readFileSync(path.join(runaway, name + '.hs'), 'utf8'), ['1+2']);
    const myId = id;
    const started = performance.now();
    while (!h.driver.lines.some((/** @type {string} */ l) => l.startsWith('@@RUN')) && performance.now() - started < 30000) await sleep(10);
    await sleep(300);
    const t0 = performance.now();
    rt.cancel(myId);
    const r = await Promise.race([p, sleep(GRACE_MS * 2).then(() => ({ phase: 'still running' }))]);
    const ms = performance.now() - t0;
    check(`${name}: cancel stops it (${Math.round(ms)} ms)`, r.phase === 'cancelled' && ms < RUNAWAY_MS, r);
    if (r.phase !== 'cancelled') break;
    const after = await run(good, ['123', 'x']);
    check(`${name}: the next run gives the reference`, after.phase === 'run' && after.json === ref.json, after);
  }
  // A cancel keeps the module compiled: the REPL gets Ctrl-C only in the
  // user's code, so the next test-string edit runs without an import and
  // gives the right answer.
  const loops = head + 'parser :: Parsec String () Int\nparser = do\n  s <- many1 anyChar\n  return (if s == "loop" then length [1 :: Int ..] else length s)\n';
  const warm = await run(loops, ['ab']);
  check('a module that loops on one input runs on another', warm.phase === 'run', warm);
  {
    const p = run(loops, ['loop']);
    const myId = id;
    const started = performance.now();
    while (!h.driver.lines.some((/** @type {string} */ l) => l.startsWith('@@RUN')) && performance.now() - started < 30000) await sleep(10);
    await sleep(300);
    rt.cancel(myId);
    const r = await p;
    check('its looping input is cancelled', r.phase === 'cancelled', r);
    const after = await run(loops, ['abc']);
    check('then the next input runs without compiling again', after.phase === 'run' && after.timings.compile === undefined && JSON.parse(after.json).examples[0].value === '3', after);
  }

  // A session of test-string edits keeps nothing: the driver used to hold
  // every line the REPL ever printed, a whole trace document for each run.
  // They also give the REPL nothing to compile: the serve loop reads one
  // request line for each.
  let kept = 0;
  await run(good, ['123', 'x']);
  /** @type {string[]} */
  const typed = [];
  let recording = true;
  const typeText = h.driver.type.bind(h.driver);
  h.driver.type = (/** @type {string} */ t) => { if (recording) typed.push(t); typeText(t); };
  let editMs = 0;
  // The serve loop reads ex/cancel after each run; a read it doesn't finish
  // leaves the file open until a GC.
  const FS = /** @type {any} */ (globalThis).Module.FS;
  let cancelOpen = 0;
  for (let i = 0; i < 20; i++) {
    const t0 = performance.now();
    const r = await run(good, ['123' + i, 'x']);
    editMs += performance.now() - t0;
    if (r.phase !== 'run') { check('a test-string edit runs', false, r); break; }
    kept = Math.max(kept, h.driver.lines.reduce((/** @type {number} */ n, /** @type {string} */ l) => n + l.length, 0));
    cancelOpen = Math.max(cancelOpen, FS.streams.filter((/** @type {any} */ x) => x && /ex\/cancel$/.test(x.path)).length);
  }
  recording = false;
  check(`20 test-string edits leave ex/cancel closed (at most ${cancelOpen} open)`, cancelOpen === 0, cancelOpen);
  check(`20 test-string edits leave no printed lines behind (${kept} characters)`, kept === 0, kept);
  check(`20 test-string edits type only request lines (${Math.round(editMs / 20)} ms each)`, typed.length === 20 && typed.every((t) => /^r[0-9a-f]{16}\n:delete p101-[0-9a-f]{16}\n$/.test(t)), typed.slice(0, 3));
  // Ctrl-C while the loop waits for a request is only a character to it.
  h.driver.interrupt();
  await sleep(100);
  const idle = await run(good, ['123', 'x']);
  check('a Ctrl-C between runs leaves the next run alone', idle.phase === 'run' && idle.json === ref.json, idle);
  // MicroHs reads and rewrites all of its history file for every line typed.
  const history = /** @type {any} */ (globalThis).Module.FS.readFile('/home/web_user/.mhsi').length;
  check(`the REPL's history file stays empty (${history} bytes)`, history === 0, history);

  // Long Integer chains run on MicroHs's own stack (MicroHs #634). Before it
  // each pending (+) took a C frame, and V8's stack ran out at about 1,000.
  const sum = await run(head + 'parser :: Parsec String () Integer\nparser = return (foldr (+) 0 [1 .. 100000])\n', ['x']);
  check('foldr over 100,000 Integers runs', sum.phase === 'run' && JSON.parse(sum.json).examples[0].value === '5000050000', sum);
  const terms = await run(head + 'parser :: Parsec String () Integer\nparser = chainl1 (read <$> many1 digit) (char \'+\' >> return (+))\n', [Array(1000).fill('1').join('+')]);
  check('chainl1 over 1,000 Integer terms runs', terms.phase === 'run' && JSON.parse(terms.json).examples[0].value === '1000', terms);
  check('no crash so far', crashed === null, crashed);

  const faults = spawnSync(process.execPath, [__filename, '--serve-faults', buildDir], { encoding: 'utf8', timeout: 120000 });
  check('a fault in the serve loop\'s own code still takes the cancel\'s interrupt inside the request', (faults.stdout || '').includes('FAULTS OK'), (faults.stdout || '').slice(-300) + (faults.stderr || '').slice(-300));
  const mask = spawnSync(process.execPath, [__filename, '--serve-mask', buildDir], { encoding: 'utf8', timeout: 120000 });
  check('a cancel\'s interrupt still pending when the harness throws is taken inside the request (the serve loop\'s mask)', (mask.stdout || '').includes('MASK OK'), (mask.stdout || '').slice(-300) + (mask.stderr || '').slice(-300));

  // A recursion deeper than MicroHs's stack is a crash of kind stack.
  const overflow = spawnSync(process.execPath, [__filename, '--small-stack', buildDir], { encoding: 'utf8', timeout: 120000 });
  const line = (overflow.stdout || '').split('\n').find((l) => l.startsWith('CRASH ') || l === 'NO CRASH');
  check('a recursion deeper than the stack crashes with kind stack', line === 'CRASH stack', (overflow.stdout || '').slice(-300) + (overflow.stderr || '').slice(-300));

  const loop = spawnSync(process.execPath, [__filename, '--looping-compile', buildDir], { encoding: 'utf8', timeout: 120000 });
  check(`a looping compile is still compiling ${LOOP_WAIT_MS} ms after its cancel`, (loop.stdout || '').includes('STILL COMPILING'), (loop.stdout || '').slice(-300) + (loop.stderr || '').slice(-300));

  console.log(failed ? failed + ' failed' : 'all passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
