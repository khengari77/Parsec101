/* global window */ // used only inside page.evaluate, which runs in the browser
// Issue #6: runaway programs against the heap cap and the timeout, and the
// cost of kill-and-replace. Usage: node bench/runaway.cjs SITE CHROME OUT.json [heap] [timeoutMs]
const { chromium } = require(process.env.PLAYWRIGHT_PATH || 'playwright');
const fs = require('fs'), path = require('path');
(async () => {
  const [site, chromePath, outFile, heap = '32M', timeoutMs = '5000'] = process.argv.slice(2);
  const dir = path.join(__dirname, 'runaway');
  const names = (process.env.CASES || 'LeftRecursion,ManyEmpty,Spin,Hog').split(',');
  const cases = names.map((n) =>
    [n, fs.readFileSync(path.join(dir, n + '.hs'), 'utf8'), ['1+2+3', 'xxx']]);
  const browser = await chromium.launch({ executablePath: chromePath, headless: true,
    args: ['--no-sandbox', '--disable-background-networking', '--disable-component-update'] });
  const page = await browser.newPage();
  await page.goto(site + '/bench/index.html');
  const r = await page.evaluate((a) => /** @type {any} */ (window).runaway(a), { build: '/build/parsec/', heap, timeoutMs: Number(timeoutMs), cases });
  // The tab must still respond after all of this.
  const alive = await page.evaluate(() => 1 + 1);
  const mem = await page.evaluate(() => { const m = /** @type {any} */ (performance).memory; return m ? m.usedJSHeapSize : null; });
  const out = { browser: 'Chrome for Testing ' + browser.version(), heap, timeoutMs: Number(timeoutMs), results: r, tabResponsive: alive === 2, mainThreadJsHeap: mem };
  console.log(JSON.stringify(out, null, 1));
  fs.writeFileSync(outFile, JSON.stringify(out, null, 1));
  await browser.close();
})().catch((e) => { console.error(e); process.exit(1); });
