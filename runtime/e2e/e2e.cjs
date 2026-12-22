// The Phase 2 exit gate in a real browser: the Rust worker client and the
// runtime worker in headless Chrome or Firefox, driven through the test page
// (page.mjs). Checks that each grammar gives exactly what GHC prints, the
// errors, cancels, timeouts, crashes and recovery, and a protocol mismatch.
//
//   node runtime/e2e/e2e.cjs SITE_DIR SMOKE_DIR chromium|firefox [CHROME] [RESULTS.json]
//
// SITE_DIR comes from runtime/e2e/make-site.sh, SMOKE_DIR from
// spike/scripts/smoke-native.sh. CHROME is Chrome for Testing's binary (for
// chromium); Firefox is Playwright's own build. RESULTS.json gets the
// timings, for docs/phase2-results.md.
'use strict';
const fs = require('fs');
const path = require('path');
const http = require('http');
const { chromium, firefox } = require('playwright');

const [siteDir, smokeDir, browserName, chromePath, resultsFile] = process.argv.slice(2);
if (!siteDir || !smokeDir || !['chromium', 'firefox'].includes(browserName)) {
  console.error('usage: node runtime/e2e/e2e.cjs SITE_DIR SMOKE_DIR chromium|firefox [CHROME] [RESULTS.json]');
  process.exit(2);
}

const head = 'module UserParser (parser) where\n\nimport Text.Parsec\n\n';
const good = head + 'parser :: Parsec String () [Int]\nparser = map (read . (: [])) <$> many1 digit\n';
const read = (/** @type {string} */ p) => fs.readFileSync(path.join(siteDir, p), 'utf8');

let failed = 0;
/** @type {Record<string, unknown>} */
const results = { browser: browserName, checks: {} };
// The run timeout of the clients below other than 'corpus', and the runtime's
// defaults for the run timeout and the cancel grace (crates/worker-client).
const RUN_TIMEOUT = 3000;
const DEFAULT_RUN_TIMEOUT = 5000;
const CANCEL_GRACE = 3000;
// Timings for docs/phase2-results.md.
/**
 * @param {string} key
 * @param {unknown} value
 */
function record(key, value) { results[key] = value; }
/**
 * @param {string} name
 * @param {boolean} ok
 * @param {unknown} [detail]
 */
function check(name, ok, detail) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} [${browserName}] ${name}${ok ? '' : ': ' + JSON.stringify(detail).slice(0, 500)}`);
  /** @type {any} */ (results.checks)[name] = ok;
  if (!ok) failed++;
}

// A static server for the site, with the types a browser insists on.
/** @type {Record<string, string>} */
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.hs': 'text/plain', '.json': 'application/json' };
function serve() {
  const root = path.resolve(siteDir);
  const server = http.createServer((req, res) => {
    const url = new URL(req.url || '/', 'http://x');
    const file = path.resolve(root, '.' + decodeURIComponent(url.pathname));
    if (!file.startsWith(root + path.sep) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
      res.writeHead(404).end();
      return;
    }
    res.writeHead(200, { 'content-type': TYPES[path.extname(file)] || 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => { server.listen(0, '127.0.0.1', () => resolve(server)); });
}

(async () => {
  /** @type {any} */
  const server = await serve();
  const base = `http://127.0.0.1:${server.address().port}/`;
  const browser = browserName === 'chromium'
    ? await chromium.launch({ executablePath: chromePath || undefined, args: ['--disable-background-networking', '--disable-component-update', '--no-first-run'] })
    : await firefox.launch();
  const page = await browser.newPage();
  /** @type {string[]} */
  const consoleErrors = [];
  page.on('pageerror', (e) => consoleErrors.push(String(e)));
  await page.goto(base + 'index.html');
  await page.waitForFunction(() => /** @type {any} */ (globalThis).p101ready === true, null, { timeout: 30000 });

  /** @param {string} name @param {string} src @param {string[]} ex @param {Record<string, unknown>} [opts] */
  const run = (name, src, ex, opts = {}) => page.evaluate(([n, s, e, o]) => /** @type {any} */ (globalThis).p101.run(n, s, e, o), [name, src, ex, opts]);
  /** @param {string} name @param {string} src @param {string[]} ex */
  const start = (name, src, ex) => page.evaluate(([n, s, e]) => /** @type {any} */ (globalThis).p101.start(n, s, e), [name, src, ex]);
  /** @param {number} id */
  const answer = (id) => page.evaluate((i) => /** @type {any} */ (globalThis).p101.answer(i), id);
  /** @param {string} name @param {number} id */
  const cancel = (name, id) => page.evaluate(([n, i]) => /** @type {any} */ (globalThis).p101.cancel(n, i), /** @type {[string, number]} */ ([name, id]));
  /** @param {string} name */
  const workers = (name) => page.evaluate((n) => /** @type {any} */ (globalThis).p101.workers(n), name);
  const spawned = () => page.evaluate(() => /** @type {any} */ (globalThis).p101.spawned());
  /** @param {string} name */
  const drop = (name) => page.evaluate((n) => /** @type {any} */ (globalThis).p101.drop(n), name);
  /** @param {number} ms */
  const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });

  // The corpus: each grammar equals GHC. The first run includes the boot.
  // These runs check answers, not speed, so they get a 20 s timeout, a guard
  // against hangs only. Their times are recorded, with a warning past the
  // runtime's default run timeout (5 s), what a user gets.
  const t0 = Date.now();
  await page.evaluate(() => /** @type {any} */ (globalThis).p101.make('corpus', { runTimeout: 20000, recycleAfter: false, recycleAfterRuns: false }));
  /** @type {Record<string, number>} */
  const firstMs = {};
  for (const g of ['date', 'json', 'expr']) {
    const r = await run('corpus', read(`grammars/${g}/UserParser.hs`), JSON.parse(read(`grammars/${g}/examples.json`)));
    firstMs[g] = r.ms;
    console.log(`${r.ms > DEFAULT_RUN_TIMEOUT ? 'WARN' : '    '} [${browserName}] ${g}: first run ${Math.round(r.ms)} ms${r.ms > DEFAULT_RUN_TIMEOUT ? `, past the default run timeout of ${DEFAULT_RUN_TIMEOUT} ms` : ''}`);
    const want = fs.readFileSync(path.join(smokeDir, g, 'ghc.out'), 'utf8').trim().replace(/^@@BEGIN@@/, '').replace(/@@END@@$/, '');
    check(`${g}: the JSON equals GHC's`, r.answer.answer === 'done' && r.answer.outcome.phase === 'run' && r.answer.outcome.json === want, r.answer);
    check(`${g}: compiled was reported first`, JSON.stringify(r.compiled) === '[true]', r.compiled);
  }
  record('coldToFirstMs', firstMs.date);
  record('bootAndCorpusWallMs', Date.now() - t0);
  record('corpusFirstRunMs', firstMs);
  // The reference every later "gives the reference" check compares with,
  // taken here, with the 20 s timeout: on a slow machine the 3 s 'main'
  // client's first run times out, and comparing with its missing JSON let
  // any run that also timed out pass.
  const refRun = await run('corpus', good, ['123', 'x']);
  const refJson = refRun.answer.outcome?.json;
  check('the reference module runs', refRun.answer.answer === 'done' && typeof refJson === 'string' && JSON.parse(refJson).examples[0].value === '[1,2,3]', refRun.answer);
  check('corpus: one worker answered them all', (await workers('corpus')) === 1, await workers('corpus'));
  await drop('corpus');

  // The defaults, but a 3 s run timeout keeps the runaway checks short, and no
  // recycling (tested on 'rc' below).
  await page.evaluate((t) => /** @type {any} */ (globalThis).p101.make('main', { runTimeout: t, recycleAfter: false, recycleAfterRuns: false }), RUN_TIMEOUT);

  // Errors.
  const syntax = await run('main', head + 'parser = (\n', ['1']);
  check('a syntax error is a compile answer at line 6', syntax.answer.outcome?.phase === 'compile' && syntax.answer.outcome.diagnostics[0].line === 6, syntax.answer);
  const thrown = await run('main', head + 'parser :: Parsec String () Int\nparser = error "boom"\n', ['1']);
  // An exception is the example's, not the run's: the run answers, and the
  // example has status "exception" (docs/build-plan.md).
  const thrownEx = thrown.answer.outcome?.phase === 'run' ? JSON.parse(thrown.answer.outcome.json).examples[0] : undefined;
  check('error is the example\'s exception', thrownEx?.status === 'exception' && /boom$/.test(thrownEx.exception), thrown.answer);
  const unsafe = await run('main', head + 'import System.IO.Unsafe (unsafePerformIO)\nparser = digit\n', ['1']);
  check('unsafePerformIO is rejected', unsafe.answer.outcome?.phase === 'rejected', unsafe.answer);
  const arabic = await run('main', head + 'parser :: Parsec String () String\nparser = many1 digit <?> "رقم"\n', ['x']);
  check('a raw Arabic label comes through as UTF-8', arabic.answer.outcome?.phase === 'run' && JSON.parse(arabic.answer.outcome.json).examples[0].error.rendered.includes('expecting رقم'), arabic.answer);

  // A reference, and how fast an unchanged module answers in this browser.
  const ref = await run('main', good, ['123', 'x']);
  check('reference run', ref.answer.outcome?.json === refJson, ref.answer);

  // Runaways: each times out (soft cancel), and the same worker answers the
  // next run.
  for (const name of ['Spin', 'Hog', 'LeftRecursion']) {
    const before = await spawned();
    const r = await run('main', read(`runaway/${name}.hs`), ['1+2']);
    check(`${name}: timed out (${Math.round(r.ms)} ms)`, r.answer.answer === 'timed-out' && r.ms >= RUN_TIMEOUT && r.ms < RUN_TIMEOUT + CANCEL_GRACE + 1000, r.answer);
    const after = await run('main', good, ['123', 'x']);
    check(`${name}: the next run gives the reference`, after.answer.outcome?.json === refJson, after.answer);
    const started = (await spawned()) - before;
    check(`${name}: the same worker answered, none was started`, started === 0 && (await workers('main')) === 1, { started, workers: await workers('main') });
  }

  // A newer run supersedes the run in flight; the newer one answers.
  const spin = await start('main', read('runaway/Spin.hs'), ['1']);
  await sleep(1500);
  const t1 = Date.now();
  const newer = await run('main', good + '-- newer\n', ['123', 'x']);
  const older = await answer(spin);
  check('a newer run supersedes the run in flight', older.answer.answer === 'superseded', older.answer);
  check(`the newer run answers (${Date.now() - t1} ms after it was asked)`, newer.answer.outcome?.json === refJson, newer.answer);
  record('supersedeToAnswerMs', Date.now() - t1);

  // A user cancel.
  const spin2 = await start('main', read('runaway/Spin.hs'), ['1']);
  await sleep(1500);
  const t2 = Date.now();
  await cancel('main', spin2);
  const cancelled = await answer(spin2);
  const cancelMs = Date.now() - t2;
  record('cancelMs', cancelMs);
  check(`cancel stops a running loop (${cancelMs} ms)`, cancelled.answer.answer === 'cancelled' && cancelMs < 1500, cancelled.answer);

  // Long Integer chains run on MicroHs's own stack (MicroHs #634; before it
  // each pending (+) took C stack and 1,000 of them crashed the worker).
  const chain = await run('main', head + 'parser :: Parsec String () Integer\nparser = return (foldr (+) 0 [1 .. 100000])\n', ['x']);
  check('foldr over 100,000 Integers runs', chain.answer.outcome?.phase === 'run' && JSON.parse(chain.answer.outcome.json).examples[0].value === '5000050000', chain.answer);
  await drop('main');

  // A recursion deeper than MicroHs's stack is a crash of kind stack, and a
  // new worker answers the next run. A 64K stack, so the overflow is quick.
  await page.evaluate(() => /** @type {any} */ (globalThis).p101.make('deep', { runTimeout: 20000, stack: '64K', recycleAfter: false, recycleAfterRuns: false }));
  const beforeCrash = await spawned();
  const deep = await run('deep', head + 'parser :: Parsec String () Int\nparser = return (foldr (+) 0 [1 .. 1000000])\n', ['x']);
  check('a recursion deeper than the stack crashes with kind stack', deep.answer.answer === 'crashed' && deep.answer.kind === 'stack', deep.answer);
  const afterCrash = await run('deep', good, ['123', 'x']);
  check(`after a crash a new worker answers (${Math.round(afterCrash.ms)} ms)`, afterCrash.answer.outcome?.json === refJson, afterCrash.answer);
  record('afterCrashMs', afterCrash.ms);
  check('the crash started a new worker', (await spawned()) - beforeCrash === 1, (await spawned()) - beforeCrash);
  await drop('deep');

  // Recycling: after 2 compiles the idle worker is replaced once its
  // replacement has booted (kept meanwhile, so a replacement that can't load
  // never costs it), and the next run is answered by the new one.
  await page.evaluate((t) => /** @type {any} */ (globalThis).p101.make('rc', { runTimeout: t, recycleAfter: 2 }), RUN_TIMEOUT);
  const rc1 = await run('rc', good, ['123']);
  const rc2 = await run('rc', good + '\n-- edited\n', ['123']);
  const rcStatus = await page.evaluate(() => /** @type {any} */ (globalThis).p101.status('rc'));
  const rcWorkers = await page.evaluate(() => /** @type {any} */ (globalThis).p101.workers('rc'));
  await page.waitForFunction(() => /** @type {any} */ (globalThis).p101.workers('rc') === 1, undefined, { timeout: 60000 });
  check('after 2 compiles the worker is replaced once the new one is ready', rc1.answer.answer === 'done' && rc2.answer.answer === 'done' && rcStatus === 'idle' && rcWorkers === 2, { rc1: rc1.answer, rc2: rc2.answer, rcStatus, rcWorkers });
  const rc3 = await run('rc', good, ['123', 'x']);
  check(`a recycled runtime answers the next run (${Math.round(rc3.ms)} ms)`, rc3.answer.outcome?.json === refJson, rc3.answer);
  record('afterRecycleMs', rc3.ms);
  await drop('rc');

  // A worker that speaks another protocol: refused, and broken at once (a
  // version mismatch is a stale bundle, which retrying can't fix).
  await page.evaluate(() => /** @type {any} */ (globalThis).p101.make('v2', {}, 'worker/fake-worker-v2.js'));
  const v2 = await run('v2', good, ['1']);
  check('a worker speaking protocol 2 leaves the runtime broken', v2.answer.answer === 'broken' && /protocol 2/.test(v2.answer.reason), v2.answer);
  await drop('v2');

  check('no uncaught errors on the page', consoleErrors.length === 0, consoleErrors);
  await browser.close();
  server.close();
  if (resultsFile) fs.writeFileSync(resultsFile, JSON.stringify(results, null, 2) + '\n');
  console.log(failed ? `${failed} failed` : 'all passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
