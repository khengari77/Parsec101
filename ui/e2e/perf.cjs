// What the UI costs in Chromium, on a fixture page (no worker):
//   node ui/e2e/perf.cjs DIST_DIR CHROME TRACES_DIR [VARIANT...]
//
// DIST_DIR is a release site (ui/scripts/dev.sh build --release). TRACES_DIR
// holds long-input.txt and long-cap2000.json / long-cap50000.json, written by
// `node spike/bench/runtime-cost.cjs BUILD/parsec TRACES_DIR`. VARIANT is
// fixture-expr (the expr fixture), cap2000 or cap50000 (the expr fixture page
// with the long trace in its place); default fixture-expr and cap2000.
//
// For each: loading and drawing the match view, opening the debugger, a
// debugger step (ArrowRight) and a hover over a timeline row, from Chromium's
// Performance.getMetrics (ms of main-thread work, and the DOM node count).
'use strict';
/* global requestAnimationFrame -- used only in the functions that run in the page */
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { chromium } = require('playwright');

const [distDir, chromePath, traces, ...asked] = process.argv.slice(2);
const variants = asked.length ? asked : ['fixture-expr', 'cap2000'];
if (!distDir || !chromePath || !traces || variants.some((v) => !['fixture-expr', 'cap2000', 'cap50000'].includes(v))) {
  console.error('usage: node ui/e2e/perf.cjs DIST_DIR CHROME TRACES_DIR [fixture-expr|cap2000|cap50000 ...]');
  process.exit(2);
}
const STEPS = 30;

/** @type {Record<string, string>} */
const TYPES = {
  '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm',
  '.css': 'text/css', '.json': 'application/json', '.txt': 'text/plain', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.ico': 'image/x-icon', '.woff2': 'font/woff2',
};
const root = path.resolve(distDir);
const server = http.createServer((req, res) => {
  let p = decodeURIComponent(new URL(req.url || '/', 'http://x').pathname);
  if (p.endsWith('/')) p += 'index.html';
  const f = path.join(root, p);
  if (!f.startsWith(root + path.sep) || !fs.existsSync(f) || !fs.statSync(f).isFile()) {
    res.writeHead(404);
    res.end();
    return;
  }
  res.writeHead(200, { 'content-type': TYPES[path.extname(f)] || 'application/octet-stream' });
  fs.createReadStream(f).pipe(res);
});

/** @param {import('playwright').Page} page */
const frame = (page) => page.evaluate(() => new Promise((r) => { requestAnimationFrame(() => { requestAnimationFrame(() => r(0)); }); }));
/** @param {import('playwright').CDPSession} cdp */
async function metrics(cdp) {
  const m = /** @type {{name: string, value: number}[]} */ ((await cdp.send('Performance.getMetrics')).metrics);
  /** @param {string} n */
  const g = (n) => m.find((x) => x.name === n)?.value ?? 0;
  return { script: g('ScriptDuration'), task: g('TaskDuration'), layout: g('LayoutDuration'), style: g('RecalcStyleDuration'), nodes: g('Nodes'), heap: g('JSHeapUsedSize') };
}
/** @typedef {Awaited<ReturnType<typeof metrics>>} M */
/** @param {M} a @param {M} b @param {number} [n] */
const per = (a, b, n = 1) => ({
  task: +((b.task - a.task) * 1000 / n).toFixed(1),
  script: +((b.script - a.script) * 1000 / n).toFixed(1),
  layout: +((b.layout - a.layout) * 1000 / n).toFixed(1),
  style: +((b.style - a.style) * 1000 / n).toFixed(1),
  nodes: b.nodes,
  heapMiB: +(b.heap / 2 ** 20).toFixed(1),
});

(async () => {
  await new Promise((r) => { server.listen(0, '127.0.0.1', () => r(0)); });
  const addr = /** @type {import('node:net').AddressInfo} */ (server.address());
  const base = `http://127.0.0.1:${addr.port}/`;
  const browser = await chromium.launch({ executablePath: chromePath, args: ['--headless=new'] });
  const long = fs.readFileSync(path.join(traces, 'long-input.txt'), 'utf8');
  for (const variant of variants) {
    const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
    page.on('pageerror', (e) => console.log('  pageerror', String(e).slice(0, 200)));
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Performance.enable');
    if (variant !== 'fixture-expr') {
      const trace = fs.readFileSync(path.join(traces, `long-${variant}.json`));
      await page.route('**/fixtures/golden/expr.json', (r) => r.fulfill({ contentType: 'application/json', body: trace }));
      await page.route('**/fixtures/grammars/expr/examples.json', (r) => r.fulfill({ contentType: 'application/json', body: JSON.stringify([long]) }));
    }
    const m0 = await metrics(cdp);
    await page.goto(base + '?fixture=expr');
    await page.waitForSelector('[data-panel="match-info"] .p101-facts', { timeout: 120000 });
    await frame(page);
    const m1 = await metrics(cdp);
    console.log(`${variant} load and match view: ${JSON.stringify(per(m0, m1))}`);

    const t0 = Date.now();
    await page.locator('.p101-segment', { hasText: 'Debugger' }).click({ timeout: 120000 });
    await page.waitForSelector('[data-panel="debugger"] [role=treeitem]', { timeout: 300000 });
    await frame(page);
    const m2 = await metrics(cdp);
    console.log(`${variant} open debugger (wall ${Date.now() - t0} ms): ${JSON.stringify(per(m1, m2))}`);

    await page.locator('[data-panel="debugger"] [role=tree]').first().click({ position: { x: 5, y: 5 } }).catch(() => {});
    const m3 = await metrics(cdp);
    for (let i = 0; i < STEPS; i++) await page.keyboard.press('ArrowRight');
    await frame(page);
    console.log(`${variant} debugger step, mean of ${STEPS}: ${JSON.stringify(per(m3, await metrics(cdp), STEPS))}`);

    const m5 = await metrics(cdp);
    const box = await page.locator('[data-panel="debugger"] [role=treeitem]').nth(3).boundingBox();
    if (box) for (let i = 0; i < STEPS; i++) await page.mouse.move(box.x + 200, box.y + 5 + (i % 6) * box.height);
    await frame(page);
    console.log(`${variant} row hover, mean of ${STEPS}: ${JSON.stringify(per(m5, await metrics(cdp), STEPS))}`);
    await page.close();
  }
  await browser.close();
  server.close();
})().catch((e) => {
  console.error('ERR', String(e).slice(0, 600));
  process.exit(1);
});
