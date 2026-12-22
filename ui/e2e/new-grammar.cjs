// "New grammar" and "Your grammars" in a release dist, in headless Chrome:
//   node ui/e2e/new-grammar.cjs DIST CHROME [--shots DIR]
// The button under the examples turns into a name field (Esc puts it back,
// a bad name keeps it open and says why); Enter loads a starter grammar that
// runs, listed under "Your grammars"; its edits come back after another
// grammar is clicked and after a reload; remove asks "Remove?" first; a
// stored list that doesn't read is kept under p101-mine-bad. The "Saved in
// this browser only" note is shown. No page or console errors.
// --shots DIR saves the rail in the light and the dark theme at each step.
'use strict';
/* global document -- used only in the functions that run in the page */
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const zlib = require('node:zlib');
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
const dec = (t) => (t ? JSON.parse(zlib.inflateRawSync(Buffer.from(t, 'base64url')).toString()) : null);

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

/** The stored list, as {name: source}, and the kept bad copy. */
const store = (p) => p.evaluate(() => ({ mine: localStorage.getItem('p101-mine'), bad: localStorage.getItem('p101-mine-bad'), draft: localStorage.getItem('p101-draft') }));
const mine = async (p) => {
  const s = await store(p);
  const v = s.mine ? JSON.parse(s.mine) : { list: [] };
  return Object.fromEntries(v.list.map((e) => [e.name, dec(e.doc).src]));
};
const source = (p) => p.locator('[data-panel="source"] .cm-content').first().innerText();
const tests = (p) => p.locator('[data-panel="tests"] .cm-content').first().innerText();
const gallery = (p) => p.locator('[data-panel="gallery"]');
const newButton = (p) => p.locator('[data-testid="new-grammar"]');
const field = (p) => p.locator('[data-testid="new-grammar-name"]');
const hint = (p) => p.locator('[data-testid="new-grammar-hint"]');
const entry = (p, name) => p.locator(`[data-panel="gallery"] [data-mine="${name}"]`);
const focused = (p) => p.evaluate(() => {
  const a = document.activeElement;
  return a ? a.getAttribute('data-testid') || (a.hasAttribute('data-mine') ? `mine:${a.getAttribute('data-mine')}` : a.tagName) : null;
});
// Autosave waits 500 ms after the last change; a gallery click fills on the next tick.
const quiet = (p) => p.waitForTimeout(1500);
async function open(p, url) {
  await p.goto(url);
  await p.locator('[data-panel="source"] .cm-content').first().waitFor({ timeout: 60000 });
  await quiet(p);
}
async function edit(p, text) {
  await p.locator('[data-panel="source"] .cm-content').first().click();
  await p.keyboard.press('ControlOrMeta+Home');
  await p.keyboard.insertText(text);
}
/** Waits for the run of what's on screen: the status leaves "running" and stays out of it. */
async function settled(p) {
  const bar = '[data-panel="status"]';
  for (let i = 0; i < 3; i++) {
    await p.waitForFunction((s) => document.querySelector(s)?.getAttribute('data-status') !== 'running', bar, { timeout: 120000, polling: 100 });
    await p.waitForTimeout(1200);
  }
  return p.locator(bar).getAttribute('data-status');
}
async function shot(p, name) {
  if (!shots) return;
  fs.mkdirSync(shots, { recursive: true });
  for (const theme of ['light', 'dark']) {
    await p.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme);
    await p.waitForTimeout(250);
    const box = await gallery(p).boundingBox();
    if (box) await p.screenshot({ path: path.join(shots, `${name}-${theme}.png`), clip: { x: Math.max(0, box.x - 8), y: Math.max(0, box.y - 8), width: box.width + 16, height: box.height + 16 } });
  }
  await p.evaluate(() => document.documentElement.removeAttribute('data-theme'));
}
async function context(browser, seed) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  // Once per context, not per navigation.
  await ctx.addInitScript((d) => { if (d && !sessionStorage.getItem('seeded')) { sessionStorage.setItem('seeded', '1'); localStorage.setItem('p101-mine', d); } }, seed);
  return ctx;
}

(async () => {
  const server = await serve();
  const site = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch({ executablePath: chromePath || undefined });
  const errors = [];
  const watch = (p, label) => {
    p.on('pageerror', (e) => errors.push(`${label}: page error: ${e}`));
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${label}: console error: ${m.text()}`); });
  };

  let ctx = await context(browser, null);
  let p = await ctx.newPage(); watch(p, 'new');
  await open(p, site);

  // 1. The button, and the note under it.
  check('the New grammar button is shown', (await newButton(p).isVisible()) && (await newButton(p).innerText()).includes('New grammar'));
  const note = p.locator('[data-testid="mine-note"]');
  check('the note says the grammars are saved in this browser only', (await note.isVisible()) && /saved in this browser only/i.test(await note.innerText()), await note.innerText().catch(() => null));
  check('no "Your grammars" list yet', (await p.locator('[data-testid="mine-list"]').count()) === 0);
  await shot(p, '1-button');

  // 2. A click turns it into the focused name field; Esc puts the button back.
  await newButton(p).click();
  await field(p).waitFor({ timeout: 5000 });
  check('click: the name field is shown and focused, the button hidden', (await focused(p)) === 'new-grammar-name' && !(await newButton(p).isVisible()));
  check('click: the placeholder and the hint', (await field(p).getAttribute('placeholder')) === 'name, e.g. csv' && /Enter to create · Esc to cancel/.test(await hint(p).innerText()), await hint(p).innerText());
  check('click: the hint is a polite status', (await hint(p).getAttribute('role')) === 'status' && (await hint(p).getAttribute('aria-live')) === 'polite');
  check('click: the .hs suffix', (await gallery(p).locator('.p101-new-suffix').innerText()) === '.hs');
  await shot(p, '2-open');
  await p.keyboard.press('Escape');
  await newButton(p).waitFor({ state: 'visible', timeout: 5000 });
  await p.waitForTimeout(100);
  check('Esc: the button is back and focused', (await field(p).count()) === 0 && (await focused(p)) === 'new-grammar');

  // 3. By keyboard; a bad name keeps the field open and says why.
  await p.keyboard.press('Enter');
  await field(p).waitFor({ timeout: 5000 });
  await p.waitForTimeout(100);
  check('Enter on the button opens the field', (await focused(p)) === 'new-grammar-name');
  await p.keyboard.type('bad/name');
  await p.keyboard.press('Enter');
  await p.waitForTimeout(200);
  check('a bad name: the field stays open, aria-invalid', (await field(p).isVisible()) && (await field(p).getAttribute('aria-invalid')) === 'true');
  check('a bad name: the hint says why', /letters, digits/.test(await hint(p).innerText()) && (await hint(p).getAttribute('data-status')) === 'fail', await hint(p).innerText());
  await shot(p, '3-invalid');
  await p.keyboard.press('ControlOrMeta+A');
  await p.keyboard.press('Backspace');
  await p.waitForTimeout(100);
  check('a cleared field is no longer invalid', (await field(p).getAttribute('aria-invalid')) === null && !(/letters, digits/.test(await hint(p).innerText())));
  await p.locator('[data-panel="tests"]').first().click({ position: { x: 5, y: 5 } });
  await p.waitForTimeout(200);
  check('blur while empty: the button is back', (await field(p).count()) === 0 && (await newButton(p).isVisible()));

  // 4. "csv" + Enter: selected, the starter on screen, focused, and it runs.
  await newButton(p).click();
  await field(p).waitFor({ timeout: 5000 });
  await p.keyboard.type('csv');
  await p.keyboard.press('Enter');
  await entry(p, 'csv').waitFor({ timeout: 5000 });
  await quiet(p);
  check('create: csv is listed under Your grammars, selected', (await entry(p, 'csv').getAttribute('aria-current')) === 'true' && (await p.locator('[data-testid="mine-list"]').isVisible()));
  // textContent: while the row has the focus the tag steps aside for the ×.
  const tag = await entry(p, 'csv').locator('.p101-list-item-meta').textContent();
  check('create: the entry shows its name and a mine tag', (await entry(p, 'csv').locator('.p101-mine-name').textContent()) === 'csv' && tag === 'mine', tag);
  check('create: the focus is on the new entry', (await focused(p)) === 'mine:csv', await focused(p));
  check('create: the button is back for the next one', (await field(p).count()) === 0 && (await newButton(p).isVisible()));
  check('create: no built-in is selected', (await gallery(p).locator('button.p101-list-item[aria-current="true"]:not([data-mine])').count()) === 0);
  const starter = await source(p);
  check('create: the editor shows the starter', starter.includes('module UserParser (parser) where') && starter.includes('many1 letter'), starter.slice(0, 80));
  check('create: one test string, hello', (await tests(p)).trim() === 'hello', await tests(p));
  check('create: the header and the download are named csv.hs', (await p.locator('[data-testid="source-file"]').innerText()).trim() === 'csv.hs' && (await p.locator('[data-panel="export"]').innerText().catch(() => '')).includes('csv.hs'), await p.locator('[data-testid="source-file"]').innerText());
  const status = await settled(p);
  const word = (await p.locator('[data-testid="run-word"]').innerText()).trim();
  const said = (await p.locator('[data-panel="status"]').innerText()).replace(/\s+/g, ' ').trim();
  check('create: the starter runs and passes', status === 'ok' && word === 'ok', { status, word, said });
  check('create: the list is stored', (await mine(p)).csv?.includes('many1 letter'), await store(p));

  // A name already taken, in other case, is refused.
  await newButton(p).click();
  await field(p).waitFor({ timeout: 5000 });
  await p.keyboard.type('CSV');
  await p.keyboard.press('Enter');
  await p.waitForTimeout(200);
  check('a taken name is refused', (await field(p).isVisible()) && /already have/.test(await hint(p).innerText()), await hint(p).innerText());
  await p.keyboard.press('Escape');
  await p.waitForTimeout(100);

  // 5. Edit csv, click a built-in at once, then csv: the edit is back.
  await edit(p, '-- CSV EDITED\n');
  await gallery(p).locator('button.p101-list-item:not([data-mine])').nth(1).click();
  await quiet(p);
  check('a built-in: its source on screen, csv not selected', !(await source(p)).startsWith('-- CSV EDITED') && (await entry(p, 'csv').getAttribute('aria-current')) === null);
  check('a built-in: the header is UserParser.hs again', (await p.locator('[data-testid="source-file"]').innerText()).trim() === 'UserParser.hs');
  check('a built-in: the edit made just before was saved into csv', (await mine(p)).csv?.startsWith('-- CSV EDITED'), (await mine(p)).csv?.slice(0, 30));
  await entry(p, 'csv').click();
  await quiet(p);
  check('csv again: the edit is back', (await source(p)).startsWith('-- CSV EDITED') && (await entry(p, 'csv').getAttribute('aria-current')) === 'true', (await source(p)).slice(0, 40));
  await edit(p, '-- AGAIN\n');
  await quiet(p);
  check('an edit while selected is saved into csv by autosave', (await mine(p)).csv?.startsWith('-- AGAIN\n-- CSV EDITED'), (await mine(p)).csv?.slice(0, 30));
  const s = await store(p);
  check('the draft is saved as before', dec(s.draft)?.src.startsWith('-- AGAIN'), dec(s.draft)?.src.slice(0, 30));

  // 6. A reload: csv is still listed, and selected, the draft on screen.
  await open(p, site);
  check('reload: csv is listed and selected, the draft on screen', (await entry(p, 'csv').isVisible()) && (await entry(p, 'csv').getAttribute('aria-current')) === 'true' && (await source(p)).startsWith('-- AGAIN'));
  check('reload: the note is still shown', await p.locator('[data-testid="mine-note"]').isVisible());
  await p.mouse.move(0, 0);
  await shot(p, '4-list');

  // 7. Remove asks first, forgets after 3 s, and then removes.
  const remove = gallery(p).locator('[data-testid="mine-remove"]').first();
  await remove.click();
  await p.waitForTimeout(150);
  check('remove: the × asks "Remove?", csv still listed', (await remove.innerText()).includes('Remove?') && (await entry(p, 'csv').count()) === 1);
  await shot(p, '5-remove');
  await p.waitForTimeout(3300);
  check('remove: after 3 s it is a × again', !(await remove.innerText()).includes('Remove?'));
  await remove.click();
  await p.waitForTimeout(150);
  await remove.click();
  await p.waitForTimeout(300);
  check('remove: a second press removes it, the focus on the button', (await entry(p, 'csv').count()) === 0 && (await focused(p)) === 'new-grammar', await focused(p));
  check('remove: the screen keeps the grammar', (await source(p)).startsWith('-- AGAIN'));
  await open(p, site);
  check('remove: gone after a reload', (await entry(p, 'csv').count()) === 0 && Object.keys(await mine(p)).length === 0 && (await p.locator('[data-testid="mine-list"]').count()) === 0);
  await ctx.close();

  // 8. A stored list that doesn't read is kept, not written over.
  ctx = await context(browser, 'not json');
  p = await ctx.newPage(); watch(p, 'bad');
  // The app says why it ignores the list; that warning is expected.
  await open(p, site);
  check('bad list: nothing listed', (await p.locator('[data-testid="mine-list"]').count()) === 0);
  await newButton(p).click();
  await field(p).waitFor({ timeout: 5000 });
  await p.keyboard.type('x');
  await p.keyboard.press('Enter');
  await entry(p, 'x').waitFor({ timeout: 5000 });
  const b = await store(p);
  check('bad list: kept under p101-mine-bad, and the new list saved', b.bad === 'not json' && Object.keys(await mine(p)).join() === 'x', b);
  await ctx.close();

  check('no page errors or console errors', errors.length === 0, errors);
  await browser.close();
  server.close();
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
