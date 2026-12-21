// Phase 2 measurements in a real browser, through the Rust client and the
// worker (the same page as e2e.cjs): for the JSON grammar, a code edit that
// only adds a comment, a code edit that changes a type (#18), and a
// test-string edit; then how long a soft cancel of a running loop takes.
// Writes the numbers to RESULTS.json for docs/phase2-results.md. Not a CI
// gate: CI machines are too noisy for latency.
//
//   node runtime/e2e/bench.cjs SITE_DIR chromium|firefox [CHROME] RESULTS.json [EDITS] [HEAP] [RECYCLE]
//
// RECYCLE is the number of compiles after which a worker is replaced (the
// default, 20, so the numbers include those boots), or 'off' (no recycling
// at all, after compiles or after runs).
'use strict';
const fs = require('fs');
const path = require('path');
const http = require('http');
const os = require('os');
const { chromium, firefox } = require('playwright');

const [siteDir, browserName, chromePath, resultsFile, editsArg = '20', heap = '32M', recycleArg = '20'] = process.argv.slice(2);
if (!siteDir || !['chromium', 'firefox'].includes(browserName) || !resultsFile) {
  console.error('usage: node runtime/e2e/bench.cjs SITE_DIR chromium|firefox [CHROME] RESULTS.json [EDITS] [HEAP] [RECYCLE]');
  process.exit(2);
}
const EDITS = Number(editsArg);
const recycleAfter = recycleArg === 'off' ? false : Number(recycleArg);
const read = (/** @type {string} */ p) => fs.readFileSync(path.join(siteDir, p), 'utf8');

/** @type {Record<string, string>} */
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.hs': 'text/plain', '.json': 'application/json' };
function serve() {
  const root = path.resolve(siteDir);
  const server = http.createServer((req, res) => {
    const url = new URL(req.url || '/', 'http://x');
    const file = path.resolve(root, '.' + decodeURIComponent(url.pathname));
    if (!file.startsWith(root + path.sep) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-type': TYPES[path.extname(file)] || 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => { server.listen(0, '127.0.0.1', () => resolve(server)); });
}

/** @param {number[]} xs */
function stats(xs) {
  const s = [...xs].sort((a, b) => a - b);
  const q = (/** @type {number} */ p) => s[Math.min(s.length - 1, Math.ceil(p * s.length) - 1)];
  return { n: s.length, median: Math.round(q(0.5)), p95: Math.round(q(0.95)), min: Math.round(s[0]), max: Math.round(s[s.length - 1]) };
}

(async () => {
  /** @type {any} */
  const server = await serve();
  const base = `http://127.0.0.1:${server.address().port}/`;
  const browser = browserName === 'chromium'
    ? await chromium.launch({ executablePath: chromePath || undefined, args: ['--disable-background-networking', '--disable-component-update', '--no-first-run'] })
    : await firefox.launch();
  const page = await browser.newPage();
  await page.goto(base + 'index.html');
  await page.waitForFunction(() => /** @type {any} */ (globalThis).p101ready === true, null, { timeout: 30000 });
  /** @param {string} src @param {string[]} ex */
  const run = (src, ex) => page.evaluate(([s, e]) => /** @type {any} */ (globalThis).p101.run('b', s, e), [src, ex]);

  await page.evaluate(([h, r]) => /** @type {any} */ (globalThis).p101.make('b', { heap: h, runTimeout: 60000, recycleAfter: r, recycleAfterRuns: r === false ? false : undefined }), [heap, recycleAfter]);
  const src = read('grammars/json/UserParser.hs');
  const examples = JSON.parse(read('grammars/json/examples.json'));
  // A type-changing edit: swap the first two constructors of the JSON type,
  // so everything that uses it is checked again; the output stays the same.
  const swapped = src.replace('  = JNull\n  | JBool Bool\n', '  = JBool Bool\n  | JNull\n');
  if (swapped === src) throw new Error('the JSON grammar changed; update the type-changing edit');

  const first = await run(src, examples);
  /** @type {Record<string, number[]>} */
  const ms = { commentEdit: [], typeEdit: [], examplesEdit: [] };
  for (let i = 0; i < EDITS; i++) {
    ms.commentEdit.push((await run(src + `\n-- ${i % 2 ? 'a' : 'b'}\n`, examples)).ms);
    ms.typeEdit.push((await run(i % 2 ? swapped : src, examples)).ms);
    ms.examplesEdit.push((await run(i % 2 ? swapped : src, examples.map((/** @type {string} */ e) => e + (i % 3 ? ' ' : '')))).ms);
  }
  // Soft cancel of a loop that is running.
  /** @type {number[]} */
  const cancel = [];
  for (let i = 0; i < 5; i++) {
    const id = await page.evaluate((s) => /** @type {any} */ (globalThis).p101.start('b', s, ['1']), read('runaway/Spin.hs'));
    await new Promise((r) => { setTimeout(r, 1500); });
    const t0 = Date.now();
    await page.evaluate((i2) => /** @type {any} */ (globalThis).p101.cancel('b', i2), id);
    const a = await page.evaluate((i2) => /** @type {any} */ (globalThis).p101.answer(i2), id);
    if (a.answer.answer !== 'cancelled') throw new Error('cancel: ' + JSON.stringify(a.answer));
    cancel.push(Date.now() - t0);
  }
  const results = {
    browser: browserName,
    version: browser.version(),
    heap,
    recycleAfter,
    machine: `${os.cpus()[0].model}, ${os.cpus().length} CPUs`,
    edits: EDITS,
    firstRunWithBootMs: Math.round(first.ms),
    commentEdit: stats(ms.commentEdit),
    typeEdit: stats(ms.typeEdit),
    examplesEdit: stats(ms.examplesEdit),
    cancelRunningLoopMs: stats(cancel),
  };
  console.log(JSON.stringify(results, null, 2));
  fs.writeFileSync(resultsFile, JSON.stringify(results, null, 2) + '\n');
  await browser.close();
  server.close();
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
