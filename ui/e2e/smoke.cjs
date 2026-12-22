// Smoke test of the built app (trunk's dist/) in headless Chrome, against
// the real MicroHs worker:
//   1. the page boots and the default grammar gives a result, with span marks;
//   2. typing into the test string runs it again and the marks change;
//   3. a syntax error in the source shows a diagnostic, and undoing it clears
//      it; the parse check holds the error's run back 1.5 s, and lets the
//      undo's run start after 300 ms (docs/edit-timing.md);
//   4. hovering a span mark shows its hover card;
//   5. Share gives a link, and the link in a fresh page restores the source
//      and the test string;
// and, with no worker, that every ?fixture=<name> renders. Any page error,
// console error or failed request (status 400 and up) fails the test.
//
//   node ui/e2e/smoke.cjs DIST_DIR [CHROME] [--base /sub/path/] [--only worker|fixtures] [--shots DIR]
//
// DIST_DIR is the release site (ui/scripts/dev.sh build --release, or CI's
// trunk build). It is served from a small server in this script, at --base
// (default /), which must equal the build's --public-url, with the headers
// of the site's _headers applied as Cloudflare applies them
// (ci/headers-file.cjs), and _headers itself not served. CHROME is the
// browser's binary (CI: Chrome for Testing); without it Playwright's own.
// --shots DIR saves a screenshot of the page at each failure.
// Timeouts are generous: a run that doesn't recompile takes about 4 s on a
// slow laptop, 1 s on CI.
'use strict';
/* global document, MutationObserver -- used only in the functions that run in the page */
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { chromium } = require('playwright');
const headersFile = require('../../ci/headers-file.cjs');

const args = process.argv.slice(2);
/** @param {string} name */
function flag(name) {
  const i = args.indexOf(name);
  if (i < 0) return undefined;
  const v = args[i + 1];
  args.splice(i, 2);
  return v;
}
const base = flag('--base') || '/';
const only = flag('--only');
const shots = flag('--shots');
const [distDir, chromePath] = args;
if (!distDir || !base.startsWith('/') || !base.endsWith('/') || (only && !['worker', 'fixtures'].includes(only))) {
  console.error('usage: node ui/e2e/smoke.cjs DIST_DIR [CHROME] [--base /sub/path/] [--only worker|fixtures] [--shots DIR]');
  process.exit(2);
}

const BOOT_MS = 240000; // first load: fetch and start MicroHs, compile, run
const RUN_MS = 120000; // one edit: maybe a compile, then a run
const QUIET_MS = 2500; // longer than the longest debounce (crates/edit-timing)
const FIXTURES = ['json', 'date', 'expr', 'ints', 'choice', 'capped', 'unicode', 'throws'];

let failed = 0;
/** @type {import('playwright').Page | null} */
let current = null;
/**
 * @param {string} name
 * @param {boolean} ok
 * @param {unknown} [detail]
 */
async function check(name, ok, detail) {
  const more = detail === undefined ? '' : `: ${typeof detail === 'string' ? detail : JSON.stringify(detail)}`.slice(0, 600);
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${more}`);
  if (ok) return;
  failed++;
  if (shots && current) {
    fs.mkdirSync(shots, { recursive: true });
    const file = path.join(shots, `${failed}-${name.replace(/[^a-z0-9]+/gi, '-').slice(0, 60)}.png`);
    await current.screenshot({ path: file, fullPage: true }).catch(() => {});
  }
}

// A static server for the site at `base`, with the types a browser insists on.
/** @type {Record<string, string>} */
const TYPES = {
  '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm',
  '.css': 'text/css', '.json': 'application/json', '.txt': 'text/plain', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.ico': 'image/x-icon', '.woff2': 'font/woff2',
};
/** @returns {Promise<http.Server>} */
function serve() {
  const root = path.resolve(distDir);
  const rulesFile = path.join(root, '_headers');
  const rules = fs.existsSync(rulesFile) ? headersFile.parse(fs.readFileSync(rulesFile, 'utf8')) : [];
  const server = http.createServer((req, res) => {
    const url = new URL(req.url || '/', 'http://x');
    if (!url.pathname.startsWith(base)) { res.writeHead(404).end(); return; }
    let rel;
    try { rel = decodeURIComponent(url.pathname.slice(base.length)); } catch { res.writeHead(400).end(); return; }
    if (rel === '' || rel.endsWith('/')) rel += 'index.html';
    const file = path.resolve(root, rel);
    if (!file.startsWith(root + path.sep) || file === rulesFile || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
      res.writeHead(404).end();
      return;
    }
    const type = TYPES[path.extname(file)] || 'application/octet-stream';
    res.writeHead(200, headersFile.headersFor(rules, `/${url.pathname.slice(base.length)}`, type).headers);
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => { server.listen(0, '127.0.0.1', () => resolve(server)); });
}

/**
 * A page that records its errors into `errors`, and counts the runs that
 * ended (`window.__p101runs`).
 * @param {import('playwright').BrowserContext} context
 * @param {string[]} errors
 * @param {string} label
 */
async function newPage(context, errors, label) {
  const page = await context.newPage();
  page.on('pageerror', (e) => errors.push(`${label}: page error: ${e}`));
  page.on('console', (m) => { if (m.type() === 'error') errors.push(`${label}: console error: ${m.text()}`); });
  page.on('response', (r) => { if (r.status() >= 400) errors.push(`${label}: HTTP ${r.status()} ${r.url()}`); });
  page.on('requestfailed', (r) => errors.push(`${label}: request failed: ${r.url()} ${r.failure()?.errorText}`));
  await page.addInitScript(() => {
    const w = /** @type {any} */ (globalThis);
    w.__p101runs = 0;
    w.__p101starts = [];
    // A run ends when the status bar's data-status leaves "running". (It
    // can be "running" from the start, so entering it isn't counted as a
    // run; it is kept as a start time, for the edit pauses.)
    new MutationObserver((records) => {
      for (const r of records) {
        const el = /** @type {Element} */ (r.target);
        if (!el.matches('[data-panel="status"]')) continue;
        const now = el.getAttribute('data-status');
        if (r.oldValue === 'running' && now !== 'running') w.__p101runs++;
        if (r.oldValue !== 'running' && now === 'running') w.__p101starts.push(performance.now());
      }
    }).observe(document, { subtree: true, attributes: true, attributeOldValue: true, attributeFilter: ['data-status'] });
  });
  current = page;
  return page;
}

/** @param {import('playwright').Page} page */
const runs = (page) => page.evaluate(() => /** @type {any} */ (globalThis).__p101runs);
/** The page's clock, in ms. @param {import('playwright').Page} page */
const pageNow = (page) => page.evaluate(() => performance.now());
/**
 * How long after `t0` (pageNow) the first run started, or null.
 * @param {import('playwright').Page} page @param {number} t0
 */
const startedAfter = (page, t0) => page.evaluate((t) => {
  const s = /** @type {number[]} */ (/** @type {any} */ (globalThis).__p101starts).find((x) => x > t);
  return s === undefined ? null : Math.round(s - t);
}, t0);
/** @param {import('playwright').Page} page */
const word = (page) => page.locator('[data-testid="run-word"]').innerText().then((t) => t.trim());
/** @param {import('playwright').Page} page */
const statusText = (page) => page.locator('[data-panel="status"]').innerText().then((t) => t.replace(/\s+/g, ' ').trim());

/**
 * Waits until more than `before` runs have ended, and no other ends for
 * QUIET_MS (so a debounced rerun can't land after it).
 * @param {import('playwright').Page} page
 * @param {number} before
 * @param {number} timeout
 */
async function settle(page, before, timeout) {
  const t0 = Date.now();
  await page.waitForFunction((n) => {
    const w = /** @type {any} */ (globalThis);
    const bar = document.querySelector('[data-panel="status"]');
    return w.__p101runs > n && bar !== null && bar.getAttribute('data-status') !== 'running';
  }, before, { timeout, polling: 100 });
  for (;;) {
    const n = await runs(page);
    await page.waitForTimeout(QUIET_MS);
    const still = await page.evaluate(() => document.querySelector('[data-panel="status"]')?.getAttribute('data-status'));
    if (still !== 'running' && (await runs(page)) === n) break;
    if (Date.now() - t0 > timeout) throw new Error(`no quiet moment in ${timeout} ms`);
    await page.waitForFunction(() => document.querySelector('[data-panel="status"]')?.getAttribute('data-status') !== 'running', null, { timeout, polling: 100 });
  }
  return Date.now() - t0;
}

/** The span marks in the test string, as `data-span=text` pairs. @param {import('playwright').Page} page */
const marks = (page) => page.locator('[data-panel="tests"] .cm-content [data-span]')
  .evaluateAll((els) => els.map((e) => `${e.getAttribute('data-span')}=${e.textContent}`));
/**
 * An editor's whole text, copied with the keyboard. (CodeMirror draws only
 * the lines in view, so the DOM may not hold all of it.) The page's context
 * needs the clipboard permissions.
 * @param {import('playwright').Page} page @param {string} panel
 */
async function editorText(page, panel) {
  await page.locator(`[data-panel="${panel}"] .cm-content`).first().click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('ControlOrMeta+c');
  const text = await page.evaluate(() => navigator.clipboard.readText());
  await page.keyboard.press('ControlOrMeta+Home');
  return text;
}
/** @param {import('playwright').Page} page */
const diagnostics = (page) => page.locator('.p101-diag-message').allInnerTexts();

/** @param {import('playwright').Browser} browser @param {string} origin */
async function worker(browser, origin) {
  const errors = /** @type {string[]} */ ([]);
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  const page = await newPage(context, errors, 'worker');
  const site = origin + base;

  // 1. Boot, and the default grammar's result.
  await page.goto(site);
  let ms = await settle(page, 0, BOOT_MS);
  let w = await word(page);
  await page.locator('[data-panel="tests"] .cm-content [data-span]').first().waitFor({ timeout: 30000 }).catch(() => {});
  const first = await marks(page);
  await check(`boot: the default grammar runs (${ms} ms)`, w === 'ok', await statusText(page));
  await check('boot: span marks in the test string', first.length > 0, first.length);
  // The status bar's Licences link, resolved against the page, so under --base too.
  const href = await page.locator('[data-testid="licences"]').evaluate((a) => /** @type {HTMLAnchorElement} */ (a).href).catch(() => '');
  const notices = href ? await page.request.get(href) : null;
  const noticesText = notices && notices.ok() ? await notices.text() : '';
  await check('status bar: the Licences link opens THIRD_PARTY_NOTICES.txt', noticesText.startsWith('Third-party notices'), href);

  // 2. A new test string: it runs again, and the marks follow it.
  const tests = page.locator('[data-panel="tests"] .cm-content').first();
  let before = await runs(page);
  await tests.click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.insertText('[1, {"k": [true, null]}]');
  ms = await settle(page, before, RUN_MS);
  w = await word(page);
  const second = await marks(page);
  await check(`test string: a new run (${ms} ms)`, w === 'ok', await statusText(page));
  await check('test string: the marks changed', second.length > 0 && second.join('\n') !== first.join('\n'), second.slice(0, 8));
  await check('test string: the marks cover the new text', second.some((m) => m.endsWith('=true')) && second.some((m) => m.endsWith('=null')), second.slice(0, 12));

  // 3. A syntax error in the source, then undo it.
  const source = page.locator('[data-panel="source"] .cm-content').first();
  before = await runs(page);
  await source.click();
  await page.keyboard.press('ControlOrMeta+End');
  let t0 = await pageNow(page);
  await page.keyboard.insertText('\nbroken = = 1\n');
  ms = await settle(page, before, RUN_MS);
  let pause = await startedAfter(page, t0);
  w = await word(page);
  let diags = await diagnostics(page);
  await check(`syntax error: compile error (${ms} ms)`, w === 'compile error', await statusText(page));
  await check('syntax error: a diagnostic in the source', diags.length > 0, diags);
  // 1.5 s when the parse check says it doesn't parse; it was 700 ms always.
  await check(`syntax error: its run waits for the parse check's long pause (started after ${pause} ms)`, pause !== null && pause >= 1200, pause);
  before = await runs(page);
  t0 = await pageNow(page);
  await page.keyboard.press('ControlOrMeta+z');
  ms = await settle(page, before, RUN_MS);
  pause = await startedAfter(page, t0);
  w = await word(page);
  diags = await diagnostics(page);
  await check(`syntax error fixed: ok again (${ms} ms)`, w === 'ok', await statusText(page));
  // 300 ms when it parses, with room for a slow machine; 700 ms before.
  await check(`syntax error fixed: its run starts after the short pause (started after ${pause} ms)`, pause !== null && pause < 650, pause);
  await check('syntax error fixed: no diagnostic', diags.length === 0, diags);

  // 4. The hover card of a span mark.
  const mark = page.locator('[data-panel="tests"] .cm-content [data-span]').first();
  await mark.hover();
  const card = page.locator('.p101-tooltip-card');
  const shown = await card.first().waitFor({ state: 'visible', timeout: 10000 }).then(() => true, () => false);
  await check('hover: a span mark shows its card', shown, shown ? await card.first().innerText() : 'no .p101-tooltip-card');
  await page.mouse.move(0, 0);

  // 5. Share, then open the link in a fresh page.
  /** @param {import('playwright').Page} p */
  const draftOf = (p) => p.evaluate(() => localStorage.getItem('p101-draft'));
  // The draft so far, which the shared version below differs from.
  const ownDraft = await draftOf(page);
  await check('draft: an edit saves a draft', typeof ownDraft === 'string' && ownDraft.length > 20, ownDraft);
  before = await runs(page);
  await source.click();
  await page.keyboard.press('ControlOrMeta+Home');
  await page.keyboard.insertText('-- shared by the smoke test\n');
  await settle(page, before, RUN_MS);
  const sharedSource = await editorText(page, 'source');
  const sharedTest = await editorText(page, 'tests');
  await page.locator('[data-panel="share"]').click();
  await page.locator('[data-panel="share"]').filter({ hasText: /Link copied|Link in address bar/ }).waitFor({ timeout: 10000 });
  const copied = await page.evaluate(() => navigator.clipboard.readText()).catch(() => '');
  const link = copied || page.url();
  await check('share: a link with a fragment', link.startsWith(site) && link.includes('#') && link.length > site.length + 20, link.slice(0, 120));
  await check('share: the clipboard holds the link in the address bar', copied === page.url(), { copied: copied.slice(0, 80), url: page.url().slice(0, 80) });

  const fresh = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  await fresh.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  // The fresh page's visitor has a draft of their own.
  await fresh.addInitScript((d) => { if (d && !localStorage.getItem('p101-draft')) localStorage.setItem('p101-draft', d); }, ownDraft);
  const page2 = await newPage(fresh, errors, 'shared link');
  await page2.goto(link);
  ms = await settle(page2, 0, BOOT_MS);
  await check(`share: the link runs in a fresh page (${ms} ms)`, (await word(page2)) === 'ok', await statusText(page2));
  const gotSource = await editorText(page2, 'source');
  const gotTest = await editorText(page2, 'tests');
  await check('share: the source is restored', gotSource === sharedSource && gotSource.startsWith('-- shared by the smoke test'),
    { lines: gotSource.split('\n').length, want: sharedSource.split('\n').length, head: gotSource.slice(0, 60) });
  await check('share: the test string is restored', gotTest === sharedTest, { got: gotTest, want: sharedTest });
  // Opening the link leaves the visitor's draft alone (autosave waits 500 ms
  // after a change); their first edit replaces it.
  await page2.waitForTimeout(1500);
  let draft = await draftOf(page2);
  await check('share: opening a link keeps the draft', draft === ownDraft, { got: (draft || '').slice(0, 60), want: (ownDraft || '').slice(0, 60) });
  before = await runs(page2);
  await page2.locator('[data-panel="source"] .cm-content').first().click();
  await page2.keyboard.press('ControlOrMeta+Home');
  await page2.keyboard.insertText('-- edited after opening the link\n');
  await settle(page2, before, RUN_MS);
  await page2.waitForTimeout(1000);
  draft = await draftOf(page2);
  await check('share: an edit after opening a link saves the draft', typeof draft === 'string' && draft !== ownDraft, (draft || '').slice(0, 60));

  await check('worker: no page errors, console errors or failed requests', errors.length === 0, errors);
  await fresh.close();
  await context.close();
}

/** @param {import('playwright').Browser} browser @param {string} origin */
async function fixtures(browser, origin) {
  const errors = /** @type {string[]} */ ([]);
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  for (const name of FIXTURES) {
    const page = await newPage(context, errors, `fixture ${name}`);
    // No worker in fixture mode: a request for it is an error.
    page.on('request', (r) => { if (/\/worker\/|mhs-embed/.test(r.url())) errors.push(`fixture ${name}: fetched ${r.url()}`); });
    await page.goto(`${origin}${base}?fixture=${name}`);
    // The page starts idle, whose status is also "ok": wait for the trace's
    // own line ("N of M examples parse"). Only the capped fixture truncates.
    const want = name === 'capped' ? ['warn'] : ['ok', 'fail'];
    const done = await page.waitForFunction((statuses) => {
      const bar = document.querySelector('[data-panel="status"]');
      const s = bar && bar.getAttribute('data-status');
      return !!bar && /examples parse/.test(bar.textContent || '') && statuses.includes(s || '');
    }, want, { timeout: RUN_MS, polling: 100 }).then(() => true, () => false);
    // The marks are drawn a moment after the status line.
    const drawn = await page.locator('[data-panel="tests"] .cm-content [data-span], [data-panel="tests"] .cm-content .p101-caret')
      .first().waitFor({ timeout: 30000 }).then(() => true, () => false);
    const src = await editorText(page, 'source').catch((e) => String(e));
    await check(`fixture ${name}: renders`, done && src.includes('module UserParser'), `${await statusText(page)} | ${src.split('\n')[0]}`);
    await check(`fixture ${name}: span marks or an error caret in the test string`, drawn, (await marks(page)).length);
    if (name === 'throws') {
      // Two of its four test strings throw; the other two keep their rows.
      const bar = await statusText(page);
      await check('fixture throws: the status line counts the exceptions', /2 of 4 examples parse · 2 threw/.test(bar), bar);
      // Test string #2, "!", threw during the parse.
      await page.locator('[data-panel="tests"] .p101-tab').nth(1).click();
      const said = await page.waitForFunction(() => {
        const t = document.querySelector('[data-panel="tests"]')?.textContent || '';
        const s = document.querySelector('[data-panel="status"]')?.textContent || '';
        return t.includes('throws an exception') && /#2 · threw: bang/.test(s);
      }, null, { timeout: 10000, polling: 100 }).then(() => true, () => false);
      await check('fixture throws: a string that threw says so in its bar and the status line', said, await statusText(page));
    }
    await page.close();
  }
  // The editors stop at what a share link holds, with a word, and cut nothing.
  const page = await newPage(context, errors, 'caps');
  await page.goto(`${origin}${base}?fixture=expr`);
  const tests = page.locator('[data-panel="tests"] .cm-content').first();
  await tests.waitFor({ timeout: RUN_MS });
  const was = await editorText(page, 'tests');
  await tests.click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.insertText('x'.repeat(16 * 1024 + 1));
  const said = await page.locator('[data-panel="tests"] .p101-refusal').waitFor({ timeout: 10000 }).then(() => true, () => false);
  const now = await editorText(page, 'tests');
  await check('caps: a test string past 16 KiB is refused with a word, the text kept', said && now === was, { said, len: now.length, was: was.length });
  const add = page.locator('[data-panel="tests"] .p101-tab-add');
  const tab = page.locator('[data-panel="tests"] .p101-tab');
  for (let n = await tab.count(); n < 100; n++) await add.click();
  const tabs = await tab.count();
  const title = await add.getAttribute('title');
  await check('caps: no test string past 100, and the add button says why', tabs === 100 && (await add.isDisabled()) && /^At most 100 /.test(title || ''),
    { tabs, title });
  await page.close();
  await check('fixtures: no page errors, console errors or failed requests', errors.length === 0, errors);
  await context.close();
}

(async () => {
  const server = await serve();
  const address = /** @type {import('node:net').AddressInfo} */ (server.address());
  const origin = `http://127.0.0.1:${address.port}`;
  const browser = await chromium.launch({
    executablePath: chromePath || undefined,
    args: ['--disable-background-networking', '--disable-component-update', '--no-first-run'],
  });
  try {
    if (only !== 'worker') await fixtures(browser, origin);
    if (only !== 'fixtures') await worker(browser, origin);
  } catch (e) {
    await check('the test ran to the end', false, String(e && /** @type {Error} */ (e).stack || e));
  } finally {
    await browser.close();
    server.close();
  }
  console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
})();
