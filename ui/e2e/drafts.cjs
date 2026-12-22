// The saved draft in a release dist, in headless Chrome:
//   node ui/e2e/drafts.cjs DIST CHROME
// A draft of the visitor's own survives a gallery click, a share link plus
// an edit, and a reload; the header's "Restore your previous draft" button
// (data-panel="restore-draft") brings it back by keyboard and swaps; with no
// draft there is no button; a stored draft that doesn't decode is kept under
// p101-draft-bad. Only storage and the editors are checked, not runs.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const zlib = require('node:zlib');
const { chromium } = require('playwright');

const [distDir, chromePath] = process.argv.slice(2);
let failed = 0;
function check(name, ok, detail) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${detail === undefined ? '' : ': ' + JSON.stringify(detail).slice(0, 300)}`);
  if (!ok) failed++;
}
const enc = (src, ex) => zlib.deflateRawSync(JSON.stringify({ v: 1, src, ex: ex.map((t) => [t]), opt: {} })).toString('base64url');
const dec = (t) => (t ? JSON.parse(zlib.inflateRawSync(Buffer.from(t, 'base64url')).toString()).src : null);
const OWN = 'module UserParser (parser) where\n\nimport Text.Parsec\n\n-- MY OWN DRAFT\nparser = many1 digit\n';
const SHARED = 'module UserParser (parser) where\n\nimport Text.Parsec\n\n-- SHARED LINK\nparser = many1 letter\n';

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

const store = (p) => p.evaluate(() => ({
  draft: localStorage.getItem('p101-draft'), prev: localStorage.getItem('p101-draft-prev'),
  outside: localStorage.getItem('p101-draft-outside'), bad: localStorage.getItem('p101-draft-bad'),
}));
const source = (p) => p.locator('[data-panel="source"] .cm-content').first().innerText();
const button = (p) => p.locator('[data-panel="restore-draft"]');
const shown = async (p) => (await button(p).count()) > 0 && (await button(p).isVisible());
// Autosave waits 500 ms after the last change; the gallery fills on the next tick.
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
  await quiet(p);
}
async function restoreByKeyboard(p) {
  await button(p).focus();
  await p.keyboard.press('Enter');
  await quiet(p);
}
async function context(browser, seed) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  // Once per context, not per navigation.
  await ctx.addInitScript((d) => { if (d && !sessionStorage.getItem('seeded')) { sessionStorage.setItem('seeded', '1'); localStorage.setItem('p101-draft', d); } }, seed);
  return ctx;
}

(async () => {
  const server = await serve();
  const site = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch({ executablePath: chromePath || undefined });
  const errors = [];
  const watch = (p, label) => p.on('pageerror', (e) => errors.push(`${label}: ${e}`));
  const own = enc(OWN, ['123']);

  // 1. Draft A, a gallery click: A is set aside and can be restored.
  let ctx = await context(browser, own);
  let p = await ctx.newPage(); watch(p, 'gallery');
  await open(p, site);
  check('gallery: the draft is on screen, no button', (await source(p)).includes('MY OWN DRAFT') && !(await shown(p)));
  await p.locator('[data-panel="gallery"] button.p101-list-item').nth(1).click();
  await quiet(p);
  let s = await store(p);
  check('gallery: the click leaves the draft alone', dec(s.draft) === OWN, dec(s.draft));
  check('gallery: the draft is set aside', dec(s.prev) === OWN, dec(s.prev));
  check('gallery: the button is shown', await shown(p));
  await edit(p, '-- GALLERY EDITED\n');
  s = await store(p);
  check('gallery: an edit saves the gallery grammar, A stays aside', dec(s.draft).startsWith('-- GALLERY EDITED') && dec(s.prev) === OWN && s.outside === '1', { d: dec(s.draft).slice(0, 30), o: s.outside });
  await open(p, site);
  check('gallery: after a reload the edit is on screen and the button shown', (await source(p)).startsWith('-- GALLERY EDITED') && (await shown(p)));
  await restoreByKeyboard(p);
  s = await store(p);
  check('gallery: Enter on the button puts A back', (await source(p)).includes('MY OWN DRAFT') && dec(s.draft) === OWN, (await source(p)).slice(0, 60));
  check('gallery: the edit is set aside in its place', dec(s.prev).startsWith('-- GALLERY EDITED') && s.outside === null, s.outside);
  await restoreByKeyboard(p);
  s = await store(p);
  check('gallery: restoring again swaps back, losing neither', (await source(p)).startsWith('-- GALLERY EDITED') && dec(s.prev) === OWN);
  await ctx.close();

  // 2. Draft A, open link B, edit, reload without the fragment: A comes back.
  ctx = await context(browser, own);
  p = await ctx.newPage(); watch(p, 'link');
  await open(p, `${site}#${enc(SHARED, ['abc'])}`);
  s = await store(p);
  check('link: the shared module is on screen, A set aside', (await source(p)).includes('SHARED LINK') && dec(s.draft) === OWN && dec(s.prev) === OWN && (await shown(p)));
  await edit(p, '-- LINK EDITED\n');
  s = await store(p);
  check('link: the edit is saved, A still aside', dec(s.draft).startsWith('-- LINK EDITED') && dec(s.prev) === OWN);
  await open(p, site);
  check('link: a reload without the fragment shows the edit and the button', (await source(p)).startsWith('-- LINK EDITED') && (await shown(p)));
  await restoreByKeyboard(p);
  check('link: A is back', (await source(p)).includes('MY OWN DRAFT') && dec((await store(p)).draft) === OWN);
  await ctx.close();

  // 3. No draft: a gallery click and an edit show no button.
  ctx = await context(browser, null);
  p = await ctx.newPage(); watch(p, 'none');
  await open(p, site);
  await p.locator('[data-panel="gallery"] button.p101-list-item').nth(1).click();
  await quiet(p);
  await edit(p, '-- FIRST EDIT\n');
  s = await store(p);
  check('no draft: no button and nothing set aside', !(await shown(p)) && s.prev === null && dec(s.draft).startsWith('-- FIRST EDIT'), s.prev);
  await ctx.close();

  // 4. A stored draft that doesn't decode is kept before the first save.
  ctx = await context(browser, 'AAAA');
  p = await ctx.newPage(); watch(p, 'bad');
  await open(p, site);
  await edit(p, '-- AFTER A BAD DRAFT\n');
  s = await store(p);
  check('bad draft: kept under p101-draft-bad, and the edit saved', s.bad === 'AAAA' && dec(s.draft).startsWith('-- AFTER A BAD DRAFT'), s);
  await ctx.close();

  check('no page errors', errors.length === 0, errors);
  await browser.close();
  server.close();
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
