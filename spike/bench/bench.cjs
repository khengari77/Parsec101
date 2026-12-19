/* global window */ // used only inside page.evaluate, which runs in the browser
// Issue #5/#6 benchmark: drives bench/index.html in Chrome through Playwright.
// Usage: node bench/bench.cjs SITE_URL CHROME_PATH OUT.json [heap] [edits]
const { chromium } = require(process.env.PLAYWRIGHT_PATH || 'playwright');
const fs = require('fs');

(async () => {
  const [site, chromePath, outFile, heap = '32M', edits = '20', build = '/build/parsec/', only = ''] = process.argv.slice(2);
  const browser = await chromium.launch({ executablePath: chromePath, headless: true, args: ['--no-sandbox', '--disable-background-networking', '--disable-component-update'] });
  const version = browser.version();
  /** @type {any} */
  const results = { browser: 'Chrome for Testing ' + version, heap, build, startedAt: new Date().toISOString(), grammars: [] };
  for (const grammar of (only ? only.split(',') : ['date', 'json', 'expr'])) {
    const page = await browser.newPage();
    page.on('console', (m) => { if (m.type() === 'error') console.error('[page]', m.text()); });
    await page.goto(site + '/bench/index.html');
    const r = await page.evaluate((a) => /** @type {any} */ (window).bench(a), { grammar, build, heap, edits: Number(edits) });
    console.log(grammar, JSON.stringify({ boot: r.bootMs, cold: r.coldToFirstMs, warm: r.warm, exampleEdit: r.exampleEdit.median, in1k: [r.input1k.wallMs.median, r.input1k.parsedOk], in100k: [r.input100k.wallMs.median, r.input100k.parsedOk] }));
    results.grammars.push(r);
    await page.close();
  }
  if (!only) {
  // Cold start over a throttled connection, cache disabled (50 Mbit/s, 20 ms RTT).
  {
    const ctx = await browser.newContext();
    const page = await ctx.newPage();
    const cdp = await ctx.newCDPSession(page);
    await cdp.send('Network.enable');
    await cdp.send('Network.setCacheDisabled', { cacheDisabled: true });
    await cdp.send('Network.emulateNetworkConditions', { offline: false, latency: 20, downloadThroughput: 50e6 / 8, uploadThroughput: 10e6 / 8 });
    await page.goto(site + '/bench/index.html');
    const r = await page.evaluate((a) => /** @type {any} */ (window).bench(a), { grammar: 'json', build, heap, edits: 0 });
    results.throttledColdStart = { network: '50 Mbit/s down, 20 ms latency, no cache, uncompressed files', bootMs: r.bootMs, coldToFirstMs: r.coldToFirstMs };
    console.log('throttled', JSON.stringify(results.throttledColdStart));
    await ctx.close();
  }
  }
  await browser.close();
  fs.writeFileSync(outFile, JSON.stringify(results, null, 1));
})().catch((e) => { console.error(e); process.exit(1); });
