// Smoke test of a running UI (ui/scripts/dev.sh serve, or any server of
// ui/dist/) in headless Chrome or Firefox, with runtime/e2e's Playwright:
//   1. ?fixture=json renders the golden trace, with span marks in the test editor;
//   2. the plain page boots the worker and gets a v1 trace for the JSON grammar.
// Usage: node ui/scripts/smoke.cjs URL [chromium|firefox] [CHROME_PATH]
// Needs: npm ci --prefix runtime/e2e, or P101_PLAYWRIGHT=/path/to/node_modules/playwright;
// and a browser: Playwright's, or CHROME_PATH.
const path = require('node:path');
const { chromium, firefox } = require(process.env.P101_PLAYWRIGHT || path.join(__dirname, '../../runtime/e2e/node_modules/playwright'));

const [base = 'http://127.0.0.1:8101/', browserName = 'chromium', chromePath] = process.argv.slice(2);

async function main() {
  const browser = await (browserName === 'firefox' ? firefox : chromium).launch(
    browserName === 'chromium' && chromePath ? { executablePath: chromePath } : {},
  );
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  let failed = false;
  const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
  const status = page.locator('[data-testid=run-status]');

  let t0 = Date.now();
  await page.goto(new URL('?fixture=json', base).href);
  await status.filter({ hasText: 'examples parse' }).waitFor({ timeout: 30000 });
  check(true, `fixture: "${await status.textContent()}" in ${Date.now() - t0} ms`);
  const marks = await page.locator('[data-panel=tests] .p101-span').count();
  check(marks > 0, `fixture: ${marks} span marks in the test editor`);
  const source = await page.locator('[data-panel=source] .cm-content').textContent();
  check(source.includes('module UserParser'), 'fixture: the source editor holds the grammar');

  t0 = Date.now();
  await page.goto(base);
  await status.filter({ hasText: /examples parse|error|crashed|broken|timed out|threw|refused/ }).waitFor({ timeout: 180000 });
  const text = await status.textContent();
  check(text.includes('examples parse'), `worker: "${text}" in ${Date.now() - t0} ms`);
  const raw = JSON.parse(await page.locator('[data-testid=raw-answer]').textContent());
  const doc = raw.answer === 'done' && raw.outcome.phase === 'run' ? JSON.parse(raw.outcome.json) : null;
  check(doc && doc.version === 1, `worker: answer ${raw.answer}, trace version ${doc && doc.version}, ${doc && doc.examples.length} examples`);
  const wmarks = await page.locator('[data-panel=tests] .p101-span').count();
  check(wmarks > 0, `worker: ${wmarks} span marks in the test editor`);

  for (const e of errors) console.log(`page error: ${e}`);
  await browser.close();
  process.exit(failed ? 1 : 0);
}
main().catch((e) => { console.error(e); process.exit(1); });
