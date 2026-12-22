// "New grammar" and "Your grammars" in a release dist, in headless Chrome:
//   node ui/e2e/new-grammar.cjs DIST CHROME [--shots DIR]
// The button under the examples turns into a name field (Esc puts it back,
// a bad name keeps it open and says why); Enter loads a starter grammar that
// runs, listed under "Your grammars"; its edits come back after another
// grammar is clicked and after a reload; remove asks "Remove?" first (a
// double-click doesn't answer it); a stored list that doesn't read is kept
// under p101-mine-bad. The "Saved in this browser only" note is shown. Two
// tabs keep each other's grammars. A grammar put back on screen (Restore,
// a link) is selected again. A click on the selected grammar keeps an edit
// not yet saved, and so do a click on another, Restore and a link. A failed
// write is shown; a list with one bad entry keeps the rest. No page or
// console errors.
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
/** A share link (or a stored doc) of `src` with the test strings `ex`, as the app encodes it. */
const enc = (src, ex) => zlib.deflateRawSync(JSON.stringify({ v: 1, src, ex: ex.map((t) => [t]), opt: {} })).toString('base64url');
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
async function open(p, url) {
  await p.goto(url);
  await p.locator('[data-panel="source"] .cm-content').first().waitFor({ timeout: 60000 });
  await newButton(p).waitFor({ state: 'visible', timeout: 10000 });
}
async function edit(p, text) {
  await p.locator('[data-panel="source"] .cm-content').first().click();
  await p.keyboard.press('ControlOrMeta+Home');
  await p.keyboard.insertText(text);
}
/** Opens the name field and waits until it has the focus (it takes it on the next frame), so typing lands in it. */
async function openField(p, name = 'the name field has the focus') {
  await newButton(p).click();
  await field(p).waitFor({ timeout: 5000 });
  return expect(name, () => focused(p), (f) => f === 'new-grammar-name');
}
/** Makes a grammar named `name` with New grammar, and waits until it is listed and selected. */
async function create(p, name) {
  await openField(p, `${name}: the name field has the focus`);
  await p.keyboard.type(name);
  await p.keyboard.press('Enter');
  await expect(`${name} is made and selected`, () => entry(p, name).getAttribute('aria-current').catch(() => null), (c) => c === 'true');
}
// The press that removes comes this long after the one that asks: one sooner is a double-click, and doesn't count.
const pressGap = 600;
const removeButton = (p, name) => p.locator(`[data-panel="gallery"] .p101-mine-row:has([data-mine="${name}"]) [data-testid="mine-remove"]`);
/** Removes `name` with two presses of its ×. */
async function removeByTwoPresses(p, name) {
  await removeButton(p, name).click();
  await expect(`${name}: the × asks "Remove?"`, () => removeButton(p, name).innerText(), (t) => t.includes('Remove?'));
  await sleep(pressGap);
  await removeButton(p, name).click();
  await expect(`${name}: a second press removes it`, () => entry(p, name).count(), (n) => n === 0);
}
/** The test strings' tabs: the text each shows, and its dot (set only once a run has a result for that very string). */
const tabs = (p) => p.locator('[data-panel="tests"] [role="tab"]').evaluateAll((els) => els.map((e) => ({
  text: e.querySelector('.p101-tab-snippet')?.textContent ?? '',
  dot: e.querySelector('.p101-dot')?.getAttribute('data-status') ?? null,
})));
/** Clicks Export and reads the download: its suggested name and its first lines. */
async function download(p) {
  const [dl] = await Promise.all([p.waitForEvent('download', { timeout: 10000 }), p.locator('[data-panel="export"]').click()]);
  const text = fs.readFileSync(await dl.path(), 'utf8');
  return { name: dl.suggestedFilename(), lines: text.split('\n'), text };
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

const errors = [];
function watch(p, label) {
  p.on('pageerror', (e) => errors.push(`${label}: page error: ${e}`));
  p.on('console', (m) => { if (m.type() === 'error') errors.push(`${label}: console error: ${m.text()}`); });
}

/** Steps 1 to 7, a first visit: the button, the field, csv made, edited, reloaded, removed. */
async function firstVisit({ p, site }) {
  // 1. The button, and the note under it.
  check('the New grammar button is shown', (await newButton(p).isVisible()) && (await newButton(p).innerText()).includes('New grammar'));
  const note = p.locator('[data-testid="mine-note"]');
  check('the note says the grammars are saved in this browser only', (await note.isVisible()) && /saved in this browser only/i.test(await note.innerText()), await note.innerText().catch(() => null));
  check('no "Your grammars" list yet', (await p.locator('[data-testid="mine-list"]').count()) === 0);
  await shot(p, '1-button');

  // 2. A click turns it into the focused name field; Esc puts the button back.
  await newButton(p).click();
  await field(p).waitFor({ timeout: 5000 });
  await expect('click: the name field is shown and focused, the button hidden',
    async () => ({ focused: await focused(p), button: await newButton(p).isVisible() }),
    (v) => v.focused === 'new-grammar-name' && !v.button);
  check('click: the placeholder and the hint', (await field(p).getAttribute('placeholder')) === 'name, e.g. csv' && /Enter to create · Esc to cancel/.test(await hint(p).innerText()), await hint(p).innerText());
  check('click: the hint is a polite status', (await hint(p).getAttribute('role')) === 'status' && (await hint(p).getAttribute('aria-live')) === 'polite');
  check('click: the .hs suffix', (await gallery(p).locator('.p101-new-suffix').innerText()) === '.hs');
  await shot(p, '2-open');
  await p.keyboard.press('Escape');
  await expect('Esc: the button is back and focused',
    async () => ({ field: await field(p).count(), focused: await focused(p) }),
    (v) => v.field === 0 && v.focused === 'new-grammar');

  // 3. By keyboard; a bad name keeps the field open and says why.
  await p.keyboard.press('Enter');
  await field(p).waitFor({ timeout: 5000 });
  await expect('Enter on the button opens the field', () => focused(p), (f) => f === 'new-grammar-name');
  await p.keyboard.type('bad/name');
  await p.keyboard.press('Enter');
  await expect('a bad name: the field stays open, aria-invalid',
    async () => ({ visible: await field(p).isVisible(), invalid: await field(p).getAttribute('aria-invalid') }),
    (v) => v.visible && v.invalid === 'true');
  await expect('a bad name: the hint says why',
    async () => ({ text: await hint(p).innerText(), status: await hint(p).getAttribute('data-status') }),
    (v) => /letters, digits/.test(v.text) && v.status === 'fail');
  await shot(p, '3-invalid');
  await p.keyboard.press('ControlOrMeta+A');
  await p.keyboard.press('Backspace');
  await expect('a cleared field is no longer invalid',
    async () => ({ invalid: await field(p).getAttribute('aria-invalid'), text: await hint(p).innerText() }),
    (v) => v.invalid === null && !/letters, digits/.test(v.text));
  await p.locator('[data-panel="tests"]').first().click({ position: { x: 5, y: 5 } });
  await expect('blur while empty: the button is back',
    async () => ({ field: await field(p).count(), button: await newButton(p).isVisible() }),
    (v) => v.field === 0 && v.button);

  // 4. "csv" + Enter: selected, the starter on screen, focused, and it runs.
  await openField(p);
  await p.keyboard.type('csv');
  await p.keyboard.press('Enter');
  await entry(p, 'csv').waitFor({ timeout: 5000 });
  await expect('create: csv is listed under Your grammars, selected',
    async () => ({ current: await entry(p, 'csv').getAttribute('aria-current'), list: await p.locator('[data-testid="mine-list"]').isVisible() }),
    (v) => v.current === 'true' && v.list);
  // textContent: while the row has the focus the tag steps aside for the ×.
  const tag = await entry(p, 'csv').locator('.p101-list-item-meta').textContent();
  check('create: the entry shows its name and a mine tag', (await entry(p, 'csv').locator('.p101-mine-name').textContent()) === 'csv' && tag === 'mine', tag);
  await expect('create: the focus is on the new entry', () => focused(p), (f) => f === 'mine:csv');
  check('create: the button is back for the next one', (await field(p).count()) === 0 && (await newButton(p).isVisible()));
  check('create: no built-in is selected', (await gallery(p).locator('button.p101-list-item[aria-current="true"]:not([data-mine])').count()) === 0);
  await expect('create: the editor shows the starter', () => source(p), (t) => t.includes('module UserParser (parser) where') && t.includes('many1 letter'));
  await expect('create: one test string, hello', () => tests(p), (t) => t.trim() === 'hello');
  await expect('create: the header and the download are named csv.hs',
    async () => ({ header: (await p.locator('[data-testid="source-file"]').innerText()).trim(), exp: await p.locator('[data-panel="export"]').innerText().catch(() => '') }),
    (v) => v.header === 'csv.hs' && v.exp.includes('csv.hs'));
  // The tab's dot is set by a result for this very string, so it is the starter that ran.
  await expect('create: the starter runs and passes: one tab, hello, its dot ok, the run ok',
    async () => ({ tabs: await tabs(p), status: await p.locator('[data-panel="status"]').getAttribute('data-status'), word: (await p.locator('[data-testid="run-word"]').innerText()).trim() }),
    (v) => v.tabs.length === 1 && v.tabs[0].text === 'hello' && v.tabs[0].dot === 'ok' && v.status === 'ok' && v.word === 'ok', 120000);
  const dl = await download(p);
  check('create: the download is csv.hs, a Main module that runs hello',
    dl.name === 'csv.hs' && dl.lines[0] === 'module Main (main) where' && dl.text.includes('runghc csv.hs') && dl.text.includes('"hello"'),
    { name: dl.name, head: dl.lines.slice(0, 3) });
  await expect('create: the list is stored', () => mine(p), (m) => m.csv?.includes('many1 letter'));

  // A name already taken, in other case, is refused.
  await openField(p);
  await p.keyboard.type('CSV');
  await p.keyboard.press('Enter');
  await expect('a taken name is refused',
    async () => ({ visible: await field(p).isVisible(), hint: await hint(p).innerText() }),
    (v) => v.visible && /already have/.test(v.hint));
  await p.keyboard.press('Escape');
  await expect('Esc after a refusal: the button is back', () => field(p).count(), (n) => n === 0);

  // 5. Edit csv, click a built-in at once, then csv: the edit is back.
  await edit(p, '-- CSV EDITED\n');
  await gallery(p).locator('button.p101-list-item:not([data-mine])').nth(1).click();
  await expect('a built-in: its source on screen, csv not selected',
    async () => ({ src: (await source(p)).slice(0, 40), current: await entry(p, 'csv').getAttribute('aria-current') }),
    (v) => !v.src.startsWith('-- CSV EDITED') && v.src.includes('module') && v.current === null);
  await expect('a built-in: the header is UserParser.hs again', async () => (await p.locator('[data-testid="source-file"]').innerText()).trim(), (t) => t === 'UserParser.hs');
  await expect('a built-in: the edit made just before was saved into csv', async () => (await mine(p)).csv?.slice(0, 30), (t) => t?.startsWith('-- CSV EDITED'));
  await entry(p, 'csv').click();
  await expect('csv again: the edit is back',
    async () => ({ src: (await source(p)).slice(0, 40), current: await entry(p, 'csv').getAttribute('aria-current') }),
    (v) => v.src.startsWith('-- CSV EDITED') && v.current === 'true');
  await edit(p, '-- AGAIN\n');
  await expect('an edit while selected is saved into csv by autosave', async () => (await mine(p)).csv?.slice(0, 30), (t) => t?.startsWith('-- AGAIN\n-- CSV EDITED'));
  await expect('the draft is saved as before', async () => dec((await store(p)).draft)?.src.slice(0, 30), (t) => t?.startsWith('-- AGAIN'));
  const edited = await download(p);
  check('the download is the edited csv', edited.name === 'csv.hs' && edited.lines[0] === '-- AGAIN' && edited.lines[1] === '-- CSV EDITED' && edited.text.includes('module Main (main) where'), { name: edited.name, head: edited.lines.slice(0, 3) });

  // 6. A reload: csv is still listed, and selected, the draft on screen.
  await open(p, site);
  await expect('reload: csv is listed and selected, the draft on screen',
    async () => ({ visible: await entry(p, 'csv').isVisible(), current: await entry(p, 'csv').getAttribute('aria-current'), src: (await source(p)).slice(0, 30) }),
    (v) => v.visible && v.current === 'true' && v.src.startsWith('-- AGAIN'));
  check('reload: the note is still shown', await p.locator('[data-testid="mine-note"]').isVisible());
  await p.mouse.move(0, 0);
  await shot(p, '4-list');

  // 7. Remove asks first, forgets after 3 s, isn't answered by a double-click, and then removes.
  const remove = gallery(p).locator('[data-testid="mine-remove"]').first();
  await remove.click();
  await expect('remove: the × asks "Remove?", csv still listed',
    async () => ({ text: await remove.innerText(), csv: await entry(p, 'csv').count() }),
    (v) => v.text.includes('Remove?') && v.csv === 1);
  await shot(p, '5-remove');
  // The 3 s run from the press: 2 s on, it still asks.
  await p.waitForTimeout(2000);
  check('remove: 2 s on it still asks', (await remove.innerText()).includes('Remove?'));
  await expect('remove: after 3 s it is a × again', () => remove.innerText(), (t) => !t.includes('Remove?'), 3000);
  await remove.dblclick();
  await expect('remove: a double-click asks "Remove?" again, csv still listed',
    async () => ({ text: await remove.innerText(), csv: await entry(p, 'csv').count() }),
    (v) => v.text.includes('Remove?') && v.csv === 1);
  await sleep(pressGap);
  check('remove: the double-click removed nothing', (await entry(p, 'csv').count()) === 1 && 'csv' in (await mine(p)), await mine(p));
  await remove.click();
  await expect('remove: a press after it removes csv, the focus on the button',
    async () => ({ csv: await entry(p, 'csv').count(), focused: await focused(p) }),
    (v) => v.csv === 0 && v.focused === 'new-grammar');
  check('remove: the screen keeps the grammar', (await source(p)).startsWith('-- AGAIN'));
  await expect('remove: it is gone from storage', () => mine(p), (m) => Object.keys(m).length === 0);
  await open(p, site);
  check('remove: gone after a reload', (await entry(p, 'csv').count()) === 0 && Object.keys(await mine(p)).length === 0 && (await p.locator('[data-testid="mine-list"]').count()) === 0);
}

/** 8. A stored list that doesn't read is kept, not written over. The app says why it ignores the list; that warning is expected. */
async function badList({ p }) {
  check('bad list: nothing listed', (await p.locator('[data-testid="mine-list"]').count()) === 0);
  await openField(p);
  await p.keyboard.type('x');
  await p.keyboard.press('Enter');
  await entry(p, 'x').waitFor({ timeout: 5000 });
  await expect('bad list: kept under p101-mine-bad, and the new list saved',
    async () => ({ ...(await store(p)), names: Object.keys(await mine(p)).join() }),
    (v) => v.bad === 'not json' && v.names === 'x');
}

/**
 * 9. Two tabs: each change is made to the list as stored, and each tab
 * shows what the other did. Make in one and edit in the other: both stay.
 * Remove in one: an edit in the other doesn't bring it back, and the
 * other, which had it selected, keeps it on screen.
 */
async function twoTabs({ p, site, ctx }) {
  await create(p, 'csv');
  await expect('two tabs: csv is stored', () => mine(p), (m) => Object.keys(m).join() === 'csv');
  const q = await ctx.newPage(); watch(q, 'second tab');
  await open(q, site);
  await expect('two tabs: the second lists csv', () => entry(q, 'csv').count(), (n) => n === 1);
  await create(p, 'ini');
  await expect('two tabs: the first made ini, the second lists it', async () => ({ ini: await entry(q, 'ini').count(), stored: Object.keys(await mine(p)).join() }), (v) => v.ini === 1 && v.stored === 'csv,ini');
  await entry(q, 'csv').click();
  await expect('two tabs: the second selects csv', () => entry(q, 'csv').getAttribute('aria-current'), (c) => c === 'true');
  await edit(q, '-- CSV IN THE SECOND\n');
  await expect('two tabs: the second edits csv, and ini made in the first stays', async () => { const m = await mine(p); return { names: Object.keys(m).join(), csv: m.csv?.slice(0, 22) }; },
    (v) => v.names === 'csv,ini' && v.csv === '-- CSV IN THE SECOND\nm');
  // ini is still selected in the first.
  await edit(p, '-- INI IN THE FIRST\n');
  await expect('two tabs: the first edits ini, and the second\'s csv edit stays', async () => { const m = await mine(q); return { csv: m.csv?.slice(0, 21), ini: m.ini?.slice(0, 20) }; },
    (v) => v.csv === '-- CSV IN THE SECOND\n' && v.ini === '-- INI IN THE FIRST\n');
  await removeByTwoPresses(q, 'ini');
  await expect('two tabs: removed in the second, ini leaves the first\'s list and selection', async () => ({ ini: await entry(p, 'ini').count(), current: await gallery(p).locator('[data-mine][aria-current="true"]').count(), header: (await p.locator('[data-testid="source-file"]').innerText()).trim() }),
    (v) => v.ini === 0 && v.current === 0 && v.header === 'UserParser.hs');
  check('two tabs: the first keeps ini\'s text on screen', (await source(p)).startsWith('-- INI IN THE FIRST'), (await source(p)).slice(0, 30));
  await edit(p, '-- MORE\n');
  await expect('two tabs: the first\'s next edit goes into its draft', async () => dec((await store(p)).draft)?.src.slice(0, 28), (t) => t === '-- MORE\n-- INI IN THE FIRST\n');
  check('two tabs: ini doesn\'t come back, csv keeps the second\'s edit', Object.keys(await mine(p)).join() === 'csv' && (await mine(p)).csv?.startsWith('-- CSV IN THE SECOND'), await mine(p));
  // And the other way: an edit in the first of a grammar that was removed meanwhile there.
  await entry(p, 'csv').click();
  await expect('two tabs: the first selects csv, with the second\'s edit', async () => (await source(p)).slice(0, 20), (t) => t === '-- CSV IN THE SECOND');
  await removeByTwoPresses(q, 'csv');
  await edit(p, '-- LATE\n');
  await expect('two tabs: the first\'s edit after csv was removed goes into its draft', async () => dec((await store(p)).draft)?.src.slice(0, 8), (t) => t === '-- LATE\n');
  check('two tabs: csv doesn\'t come back', Object.keys(await mine(q)).length === 0, await mine(q));
  await q.close();
}

const header = async (p) => (await p.locator('[data-testid="source-file"]').innerText()).trim();
const current = (p) => gallery(p).locator('[data-mine][aria-current="true"]').getAttribute('data-mine', { timeout: 500 }).catch(() => null);
const builtin = (p, i) => gallery(p).locator('button.p101-list-item:not([data-mine])').nth(i);

/**
 * 10. A grammar of the visitor's put back on screen is selected again, as
 * on start-up: by "Restore your previous draft", and by a link (pasted in
 * the address bar of the open page) equal to it.
 */
async function putBack({ p }) {
  await create(p, 'csv');
  await edit(p, '-- MY CSV\n');
  await expect('put back: the edit is saved into csv', async () => (await mine(p)).csv?.slice(0, 10), (t) => t === '-- MY CSV\n');
  await builtin(p, 0).click();
  await expect('put back: a built-in fills the screen, csv is set aside', async () => ({ header: await header(p), current: await current(p), button: await p.locator('[data-panel="restore-draft"]').isVisible() }),
    (v) => v.header === 'UserParser.hs' && v.current === null && v.button);
  await p.locator('[data-panel="restore-draft"]').click();
  await expect('put back: Restore puts csv back on screen, selected, named csv.hs', async () => ({ src: (await source(p)).slice(0, 9), current: await current(p), header: await header(p) }),
    (v) => v.src === '-- MY CSV' && v.current === 'csv' && v.header === 'csv.hs');
  await edit(p, '-- AGAIN\n');
  await expect('put back: a further edit lands in csv', async () => (await mine(p)).csv?.slice(0, 19), (t) => t === '-- AGAIN\n-- MY CSV\n');
  // A link equal to csv, pasted in the address bar.
  const doc = JSON.parse((await store(p)).mine ?? '{}').list[0].doc;
  await builtin(p, 1).click();
  await expect('put back: another built-in, csv is no longer selected', async () => ({ header: await header(p), current: await current(p) }), (v) => v.header === 'UserParser.hs' && v.current === null);
  await p.evaluate((d) => { document.location.hash = d; }, doc);
  await expect('put back: a link equal to csv selects it', async () => ({ src: (await source(p)).slice(0, 8), current: await current(p), header: await header(p) }),
    (v) => v.src === '-- AGAIN' && v.current === 'csv' && v.header === 'csv.hs');
  await edit(p, '-- LINKED\n');
  await expect('put back: and an edit lands in csv', async () => (await mine(p)).csv?.slice(0, 18), (t) => t === '-- LINKED\n-- AGAIN');
}

// Autosave saves 500 ms after the last edit: an edit still on screen after this was not reverted by a save of an older screen.
const pastAutosave = () => sleep(1500);

/** 11. A click on the grammar that is already selected, right after an edit, keeps the edit. */
async function reclick({ p }) {
  await create(p, 'csv');
  await edit(p, '-- QUICK\n');
  await entry(p, 'csv').click();
  await pastAutosave();
  check('re-click: the edit is still on screen', (await source(p)).startsWith('-- QUICK'), (await source(p)).slice(0, 30));
  check('re-click: and saved into csv', (await mine(p)).csv?.startsWith('-- QUICK'), (await mine(p)).csv?.slice(0, 30));
  check('re-click: csv is still selected', (await current(p)) === 'csv');
}

/**
 * 12. Each way the screen is filled saves first an edit autosave hasn't
 * saved yet into the grammar it was made in: a click on another grammar,
 * Restore, and a link pasted in the address bar. Each acts at once after
 * the edit, before autosave's half second.
 */
async function actAtOnce({ p }) {
  await create(p, 'csv');
  await create(p, 'ini');
  const starter = (await mine(p)).ini;
  // Another grammar.
  await entry(p, 'csv').click();
  await expect('at once: csv selected', () => current(p), (c) => c === 'csv');
  await edit(p, '-- E1\n');
  await entry(p, 'ini').click();
  await expect('at once: a click on ini right after an edit of csv: ini on screen', async () => ({ current: await current(p), src: await source(p) }), (v) => v.current === 'ini' && v.src.startsWith('module UserParser'));
  await expect('at once: csv keeps the edit', async () => (await mine(p)).csv?.slice(0, 6), (t) => t === '-- E1\n');
  await pastAutosave();
  check('at once: ini is unchanged', (await mine(p)).ini === starter, (await mine(p)).ini?.slice(0, 30));
  // Restore. An edit of csv that autosave saves (as the draft too), a
  // built-in that sets it aside, and Restore puts csv back.
  await entry(p, 'csv').click();
  await expect('at once: csv selected again', () => current(p), (c) => c === 'csv');
  await edit(p, '-- R\n');
  await expect('at once: autosave saves it', async () => dec((await store(p)).draft)?.src.slice(0, 5), (t) => t === '-- R\n');
  await builtin(p, 0).click();
  await p.locator('[data-panel="restore-draft"]').click();
  await expect('at once: Restore puts csv back, selected', async () => ({ current: await current(p), src: (await source(p)).slice(0, 5) }), (v) => v.current === 'csv' && v.src === '-- R\n');
  await edit(p, '-- E2\n');
  await p.locator('[data-panel="restore-draft"]').click();
  await expect('at once: Restore right after an edit of csv: the built-in back on screen', async () => ({ header: await header(p), current: await current(p) }), (v) => v.header === 'UserParser.hs' && v.current === null);
  await expect('at once: csv keeps the edit made before Restore', async () => (await mine(p)).csv?.slice(0, 11), (t) => t === '-- E2\n-- R\n');
  await pastAutosave();
  check('at once: still, after autosave', (await mine(p)).csv?.startsWith('-- E2\n-- R\n'), (await mine(p)).csv?.slice(0, 30));
  // A link.
  await entry(p, 'csv').click();
  await expect('at once: csv selected once more', async () => ({ current: await current(p), src: (await source(p)).slice(0, 6) }), (v) => v.current === 'csv' && v.src === '-- E2\n');
  await edit(p, '-- E3\n');
  await p.evaluate((d) => { document.location.hash = d; }, enc('-- SHARED\nmodule UserParser (parser) where\n', ['x']));
  await expect('at once: a link right after an edit of csv: the link on screen', async () => ({ src: (await source(p)).slice(0, 9), current: await current(p) }), (v) => v.src === '-- SHARED' && v.current === null);
  await expect('at once: csv keeps the edit made before the link', async () => (await mine(p)).csv?.slice(0, 6), (t) => t === '-- E3\n');
  await pastAutosave();
  check('at once: still, after autosave', (await mine(p)).csv?.startsWith('-- E3\n-- E2\n'), (await mine(p)).csv?.slice(0, 30));
}

/** 13. When the browser won't store the list, the rail says so. */
async function storeFails({ p }) {
  await p.evaluate(() => {
    const set = Storage.prototype.setItem;
    Storage.prototype.setItem = function setItem(key, value) {
      if (key === 'p101-mine') throw new DOMException('full', 'QuotaExceededError');
      set.call(this, key, value);
    };
  });
  await create(p, 'csv');
  await expect('storage fails: the rail says the grammars are not saved',
    () => gallery(p).locator('.p101-refusal').innerText().catch(() => ''), (t) => /Couldn't save your grammars in this browser/.test(t));
  check('storage fails: csv is listed for this tab', (await entry(p, 'csv').count()) === 1);
  check('storage fails: nothing was stored', (await store(p)).mine === null);
}

const goodAndBad = JSON.stringify({ v: 1, list: [{ name: 'good', doc: enc('-- GOOD\nmodule UserParser (parser) where\n', ['x']) }, { name: 'broken', doc: 'not a doc' }] });
/** 14. A stored list with one entry that doesn't read: the other is listed, and the whole value is kept under p101-mine-bad before the list is written. The app's warning is expected. */
async function partlyBad({ p }) {
  await expect('partly bad: the good grammar is listed, the broken one not', async () => ({ good: await entry(p, 'good').count(), broken: await entry(p, 'broken').count() }), (v) => v.good === 1 && v.broken === 0);
  await entry(p, 'good').click();
  await expect('partly bad: good on screen', async () => (await source(p)).slice(0, 7), (t) => t === '-- GOOD');
  await edit(p, '-- EDIT\n');
  await expect('partly bad: the edit is saved, the list now has good only', () => mine(p), (m) => Object.keys(m).join() === 'good' && m.good?.startsWith('-- EDIT\n-- GOOD'));
  check('partly bad: the whole stored value is kept under p101-mine-bad', (await store(p)).bad === goodAndBad, (await store(p)).bad);
}

(async () => {
  const server = await serve();
  const site = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch({ executablePath: chromePath || undefined });
  // Each in a new browser context, seeded with p101-mine (or not), on a page of the site.
  const scenarios = [
    { seed: null, label: 'new', run: firstVisit },
    { seed: 'not json', label: 'bad', run: badList },
    { seed: null, label: 'first tab', run: twoTabs },
    { seed: null, label: 'put back', run: putBack },
    { seed: null, label: 're-click', run: reclick },
    { seed: null, label: 'at once', run: actAtOnce },
    { seed: null, label: 'storage fails', run: storeFails },
    { seed: goodAndBad, label: 'partly bad', run: partlyBad },
  ];
  for (const { seed, label, run } of scenarios) {
    const ctx = await context(browser, seed);
    const p = await ctx.newPage(); watch(p, label);
    await open(p, site);
    const page = { p, site, ctx };
    await run(page);
    await ctx.close();
  }

  check('no page errors or console errors', errors.length === 0, errors);
  await browser.close();
  server.close();
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
