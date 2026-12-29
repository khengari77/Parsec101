// The grammar editor's suggestions in a release dist, in headless Chrome:
//   node ui/e2e/complete.cjs DIST CHROME [--shots DIR]
// Two letters of a name open the list: `man` offers Parsec's many first,
// with its type beside it and its doc in the panel; Enter takes it. A name
// the grammar defines is offered with its signature, and Tab takes it.
// After `import qualified Text.Parsec as P`, `P.` offers Parsec's names and
// not the Prelude's. Nothing opens in a comment, even on Ctrl-Space. Esc
// closes the list and goes no further than the editor. Tab with no list
// indents. Ctrl+Enter still runs the grammar, the list open or not, and
// inserts nothing. The selected option and the panel take the theme's
// colours, light and dark. At 390x844 the list and its panel are on screen
// and the panel doesn't cover the list. No page or console errors.
// --shots DIR saves the list on the desktop, light and dark, and on a phone.
'use strict';
/* global document, window, MutationObserver, HTMLElement, requestAnimationFrame, getComputedStyle -- used only in the functions that run in the page */
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { chromium } = require('playwright');

const args = process.argv.slice(2);
const at = args.indexOf('--shots');
const shots = at >= 0 ? args.splice(at, 2)[1] : null;
const [distDir, chromePath] = args;
let failed = 0;
function check(name, ok, detail) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${detail === undefined ? '' : ': ' + JSON.stringify(detail).slice(0, 300)}`);
  if (!ok) failed++;
}

function serve() {
  const root = path.resolve(distDir);
  const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml' };
  const server = http.createServer((req, res) => {
    let rel = decodeURIComponent(new URL(req.url ?? '/', 'http://x').pathname.slice(1));
    if (rel === '' || rel.endsWith('/')) rel += 'index.html';
    const file = path.resolve(root, rel);
    if (!file.startsWith(root + path.sep) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-type': types[path.extname(file)] || 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => { server.listen(0, '127.0.0.1', () => resolve(server)); });
}

const GRAMMAR = [
  'module UserParser (parser) where',
  '',
  'import Text.Parsec',
  'import Text.Parsec.String (Parser)',
  '',
  '-- | A whole number.',
  'number :: Parser Int',
  'number = read <$> many1 digit',
  '',
  'parser :: Parser [Int]',
  "parser = number `sepBy` char ','",
  '',
].join('\n');

const sleep = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });
/** Checks `ok(get())`, reading `get` every 50 ms until it holds or `ms` pass; a failure shows the last value read. */
async function expect(name, get, ok, ms = 5000) {
  const end = Date.now() + ms;
  let v;
  for (;;) {
    try { v = await get(); } catch (e) { v = { threw: String(e) }; }
    const holds = (() => { try { return Boolean(ok(v)); } catch { return false; } })();
    if (holds || Date.now() >= end) { check(name, holds, v); return holds; }
    await sleep(50);
  }
}

const editor = (p) => p.locator('[data-panel="source"] .cm-content').first();
/** The source as the editor shows it (the grammar is short, so every line is drawn). */
const source = (p) => editor(p).innerText();
/** The line the caret is on. */
const caretLine = (p) => p.evaluate(() => {
  const s = window.getSelection();
  let n = s && s.focusNode;
  while (n && !(n instanceof window.HTMLElement && n.classList.contains('cm-line'))) n = n.parentNode;
  return n ? /** @type {HTMLElement} */ (n).textContent : null;
});
/** The list as shown: each option's name and the text beside it, which is selected, and the panel's text. */
const list = (p) => p.evaluate(() => {
  const t = document.querySelector('[data-panel="source"] .cm-tooltip-autocomplete');
  if (!t) return null;
  const options = [...t.querySelectorAll('li')].map((li) => ({
    label: li.querySelector('.cm-completionLabel')?.textContent ?? '',
    detail: li.querySelector('.cm-completionDetail')?.textContent ?? '',
    selected: li.getAttribute('aria-selected') === 'true',
  }));
  const info = document.querySelector('[data-panel="source"] .cm-completionInfo');
  return { options, info: info ? info.textContent : null };
});
/** The last query's count and outcome, as complete.js marks it on the editor: "7 12" (12 options) or "8 comment". */
const query = (p) => p.locator('[data-panel="source"] .cm-editor').first().getAttribute('data-p101-suggest');
const queryCount = async (p) => Number(((await query(p)) || '0').split(' ')[0]);

/** The selected option's and the panel's backgrounds, and the theme's colours they should be. */
const themed = (p) => p.evaluate(() => {
  const bg = (el) => (el ? getComputedStyle(el).backgroundColor : null);
  const probe = document.createElement('div');
  document.body.append(probe);
  const colour = (v) => { probe.style.backgroundColor = `var(${v})`; return bg(probe); };
  const out = {
    selected: bg(document.querySelector('[data-panel="source"] .cm-tooltip-autocomplete li[aria-selected]')),
    info: bg(document.querySelector('[data-panel="source"] .cm-completionInfo')),
    accentSoft: colour('--p101-accent-soft'),
    surface: colour('--p101-surface'),
  };
  probe.remove();
  return out;
});

/**
 * Waits for the list to show, then for CodeMirror's interactionDelay (75 ms
 * from the moment the list opened, when Enter and the arrows start to act
 * on it) to have passed: the page notes when the list was added.
 */
async function waitList(p, name) {
  const ok = await expect(name, () => list(p), (l) => l !== null && l.options.length > 0);
  if (ok) await p.waitForFunction(() => performance.now() - /** @type {any} */ (window).__p101listAt > 100, null, { timeout: 5000 });
  return ok;
}

async function prepare(p) {
  await p.addInitScript(() => {
    const w = /** @type {any} */ (window);
    w.__p101listAt = 0;
    w.__p101escapes = 0;
    w.__p101runStarts = 0;
    // When the list opens: CodeMirror keeps one element while it stays open.
    new MutationObserver((records) => {
      for (const r of records) {
        for (const n of r.addedNodes) {
          if (n instanceof HTMLElement && n.classList.contains('cm-tooltip-autocomplete')) w.__p101listAt = performance.now();
        }
        const el = /** @type {Element} */ (r.target);
        if (r.type === 'attributes' && el.matches('[data-panel="status"]') && r.oldValue !== 'running' && el.getAttribute('data-status') === 'running') w.__p101runStarts++;
      }
    }).observe(document, { subtree: true, childList: true, attributes: true, attributeOldValue: true, attributeFilter: ['data-status'] });
    // An Esc that reaches the page (layout.rs listens on window). Capture is
    // off, as the page's own listener is, so one stopped in the editor never gets here.
    window.addEventListener('keydown', (e) => { if (e.key === 'Escape') w.__p101escapes++; });
  });
}

async function open(p, site) {
  await p.goto(site);
  await editor(p).waitFor({ timeout: 60000 });
  // The grammar to work in, in place of the default one.
  await editor(p).click();
  await p.keyboard.press('ControlOrMeta+A');
  await p.keyboard.insertText(GRAMMAR);
  await expect('the grammar is in the editor', () => source(p), (t) => t.includes('number = read <$> many1 digit'));
  await p.keyboard.press('ControlOrMeta+End');
}

/** The editor and its list, light and dark (the desktop) or as they are (a phone). */
async function shot(p, name, themes) {
  if (!shots) return;
  fs.mkdirSync(shots, { recursive: true });
  for (const theme of themes) {
    if (theme) await p.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme);
    // Two frames, so the theme's colours are drawn.
    await p.evaluate(() => new Promise((r) => { requestAnimationFrame(() => requestAnimationFrame(r)); }));
    const boxes = [];
    for (const sel of ['[data-panel="source"]', '[data-panel="source"] .cm-tooltip-autocomplete', '[data-panel="source"] .cm-completionInfo']) {
      const b = await p.locator(sel).first().boundingBox().catch(() => null);
      if (b) boxes.push(b);
    }
    const vp = p.viewportSize() || { width: 1440, height: 1000 };
    const x0 = Math.max(0, Math.min(...boxes.map((b) => b.x)) - 8);
    const y0 = Math.max(0, Math.min(...boxes.map((b) => b.y)) - 8);
    const x1 = Math.min(vp.width, Math.max(...boxes.map((b) => b.x + b.width)) + 8);
    const y1 = Math.min(vp.height, Math.max(...boxes.map((b) => b.y + b.height)) + 8);
    await p.screenshot({ path: path.join(shots, `${name}${theme ? `-${theme}` : ''}.png`), clip: { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } });
  }
  await p.evaluate(() => document.documentElement.removeAttribute('data-theme'));
}

async function desktop(p) {
  // 1. `man` offers many first, with its type, and its doc in the panel.
  await p.keyboard.press('Enter');
  await p.keyboard.type('xs = man');
  if (await waitList(p, 'man: the list opens')) {
    const l = await list(p);
    check('man: many is first and selected, with its type beside it',
      l.options[0].label === 'many' && l.options[0].selected && l.options[0].detail === 'ParsecT s u m a -> ParsecT s u m [a]', l.options.slice(0, 3));
    check('man: many1 and manyTill are offered too', ['many1', 'manyTill'].every((n) => l.options.some((o) => o.label === n)), l.options.map((o) => o.label).slice(0, 8));
    await expect('man: the panel has the whole type, the doc and the module',
      async () => (await list(p))?.info,
      (i) => i.includes('many :: ParsecT s u m a -> ParsecT s u m [a]') && i.includes('many p applies the parser p zero or more times.') && i.includes('from Text.Parsec'));
    for (const theme of ['light', 'dark']) {
      await p.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme);
      await expect(`man, ${theme}: the selected option and the panel take the theme's colours`, () => themed(p),
        (v) => v.selected === v.accentSoft && v.info === v.surface && v.selected !== v.info);
    }
    await p.evaluate(() => document.documentElement.removeAttribute('data-theme'));
    await shot(p, 'desktop', ['light', 'dark']);
  }
  // 2. Enter takes it, and closes the list.
  await p.keyboard.press('Enter');
  await expect('Enter: many is put in, the list is closed, no new line',
    async () => ({ line: await caretLine(p), list: await list(p) }),
    (v) => v.line === 'xs = many' && v.list === null);

  // 3. A name the grammar defines, with its signature; Tab takes it.
  await p.keyboard.type(' numb');
  if (await waitList(p, 'numb: the list opens')) {
    const l = await list(p);
    check("numb: the grammar's own number is first, with its signature", l.options[0].label === 'number' && l.options[0].detail === 'Parser Int', l.options.slice(0, 3));
    await expect('numb: the panel says it is in this grammar, with its doc',
      async () => (await list(p))?.info, (i) => i.includes('number :: Parser Int') && i.includes('A whole number.') && i.includes('in this grammar'));
  }
  await p.keyboard.press('Tab');
  await expect('Tab: number is put in, the list is closed', async () => ({ line: await caretLine(p), list: await list(p) }),
    (v) => v.line === 'xs = many number' && v.list === null);

  // 4. Esc closes the list and doesn't reach the page; with no list it does.
  await p.keyboard.type(' di');
  await waitList(p, 'di: the list opens');
  const escapes = await p.evaluate(() => /** @type {any} */ (window).__p101escapes);
  await p.keyboard.press('Escape');
  await expect('Esc: the list is closed, the text kept', async () => ({ line: await caretLine(p), list: await list(p) }),
    (v) => v.line === 'xs = many number di' && v.list === null);
  check('Esc on the list stops in the editor', (await p.evaluate(() => /** @type {any} */ (window).__p101escapes)) === escapes);
  await p.keyboard.press('Escape');
  check('Esc with no list goes on to the page as before', (await p.evaluate(() => /** @type {any} */ (window).__p101escapes)) === escapes + 1);
  for (let i = 0; i < 3; i++) await p.keyboard.press('Backspace');
  await expect('the extra word is gone', () => caretLine(p), (t) => t === 'xs = many number');

  // 5. Qualified: after `import qualified Text.Parsec as P`, P. offers Parsec's names.
  await p.keyboard.press('ControlOrMeta+Home');
  for (let i = 0; i < 3; i++) await p.keyboard.press('ArrowDown');
  await p.keyboard.press('End');
  await expect('the caret is on the String import', () => caretLine(p), (t) => t === 'import Text.Parsec.String (Parser)');
  await p.keyboard.press('Enter');
  await p.keyboard.insertText('import qualified Text.Parsec as P');
  await p.keyboard.press('Escape');
  await p.keyboard.press('ControlOrMeta+End');
  await p.keyboard.press('Enter');
  await p.keyboard.type('ys = P.');
  await waitList(p, 'P.: the list opens at once');
  await p.keyboard.type('ma');
  await expect('P.ma: many first', async () => (await list(p))?.options[0]?.label, (l) => l === 'many');
  if (await waitList(p, 'P.ma: the list is open')) {
    const labels = (await list(p)).options.map((o) => o.label);
    check("P.ma: Parsec's names, not the Prelude's", labels.includes('manyTill') && !['map', 'mapM', 'max', 'maximum', 'maybe'].some((n) => labels.includes(n)), labels);
  }
  await p.keyboard.press('Enter');
  await expect('Enter: P.many', () => caretLine(p), (t) => t === 'ys = P.many');

  // 6. Nothing in a comment, typed or asked for.
  await p.keyboard.press('Enter');
  let n = await queryCount(p);
  await p.keyboard.type('-- man');
  await expect('a comment: the editor was asked and offered nothing', () => query(p), (q) => Number(q.split(' ')[0]) > n && q.endsWith(' comment'));
  check('a comment: no list', (await list(p)) === null);
  n = await queryCount(p);
  await p.keyboard.press('Control+Space');
  await expect('a comment, Ctrl-Space: asked again, nothing offered', () => query(p), (q) => Number(q.split(' ')[0]) > n && q.endsWith(' comment'));
  check('a comment, Ctrl-Space: no list', (await list(p)) === null);

  // 7. Tab with no list indents, and opens nothing.
  await p.keyboard.press('Enter');
  const before = await caretLine(p);
  n = await queryCount(p);
  await p.keyboard.press('Tab');
  await expect('Tab with no list indents the line', () => caretLine(p), (t) => t === `${before}  `);
  check('Tab: no list, no query', (await list(p)) === null && (await queryCount(p)) === n);

  // 8. Ctrl+Enter still runs, with the list open too, and inserts nothing.
  const bar = p.locator('[data-panel="status"]');
  // Settled: no run going and the results are of this very text, so the only run to come is the one asked for.
  await expect('the run of the edited grammar ends',
    async () => ({ status: await bar.getAttribute('data-status'), stale: await bar.getAttribute('data-stale') }),
    (v) => v.status !== 'running' && v.stale === null, 240000);
  const text = await source(p);
  let starts = await p.evaluate(() => /** @type {any} */ (window).__p101runStarts);
  await p.keyboard.press('ControlOrMeta+Enter');
  await expect('Ctrl+Enter starts a run', () => p.evaluate(() => /** @type {any} */ (window).__p101runStarts), (s) => s > starts, 10000);
  check('Ctrl+Enter inserts nothing', (await source(p)) === text);
  await expect('that run ends', () => bar.getAttribute('data-status'), (s) => s !== 'running', 120000);
  await p.keyboard.press('ArrowUp');
  await p.keyboard.press('ArrowUp');
  await p.keyboard.press('End');
  await expect('the caret is after P.many', () => caretLine(p), (t) => t === 'ys = P.many');
  await p.keyboard.press('Control+Space');
  await waitList(p, 'Ctrl-Space on P.many: the list opens');
  starts = await p.evaluate(() => /** @type {any} */ (window).__p101runStarts);
  await p.keyboard.press('ControlOrMeta+Enter');
  await expect('Ctrl+Enter with the list open starts a run', () => p.evaluate(() => /** @type {any} */ (window).__p101runStarts), (s) => s > starts, 10000);
  check('Ctrl+Enter with the list open inserts nothing', (await source(p)) === text);
}

async function phone(p) {
  await p.keyboard.press('Enter');
  await p.keyboard.type('xs = man');
  if (!(await waitList(p, 'phone: man opens the list'))) return;
  await expect('phone: the panel is shown', async () => (await list(p))?.info, (i) => typeof i === 'string' && i.includes('many ::'));
  const vp = /** @type {{ width: number, height: number }} */ (p.viewportSize());
  const boxes = [];
  for (const [what, sel] of [['the list', '.cm-tooltip-autocomplete'], ['its panel', '.cm-completionInfo']]) {
    const b = await p.locator(`[data-panel="source"] ${sel}`).first().boundingBox();
    boxes.push(b);
    check(`phone: ${what} is on screen (${vp.width}x${vp.height})`,
      b !== null && b.x >= 0 && b.y >= 0 && b.x + b.width <= vp.width && b.y + b.height <= vp.height, b);
  }
  const [l, i] = boxes;
  check("phone: the panel doesn't cover the list's options", l !== null && i !== null && (i.y >= l.y + l.height - 1 || i.y + i.height <= l.y + 1), boxes);
  const opts = await list(p);
  check('phone: many is first, with its type', opts.options[0].label === 'many' && opts.options[0].detail.startsWith('ParsecT'), opts.options[0]);
  await shot(p, 'phone-390', [null]);
}

(async () => {
  const server = await serve();
  const site = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch({ executablePath: chromePath || undefined });
  const errors = [];
  const runs = [
    { label: 'desktop', ctx: { viewport: { width: 1440, height: 1000 } }, run: desktop },
    { label: 'phone', ctx: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true }, run: phone },
  ];
  for (const { label, ctx: opts, run } of runs) {
    const ctx = await browser.newContext(opts);
    const p = await ctx.newPage();
    p.on('pageerror', (e) => errors.push(`${label}: page error: ${e}`));
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${label}: console error: ${m.text()}`); });
    await prepare(p);
    await open(p, site);
    await run(p);
    await ctx.close();
  }
  check('no page errors or console errors', errors.length === 0, errors);
  await browser.close();
  server.close();
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
