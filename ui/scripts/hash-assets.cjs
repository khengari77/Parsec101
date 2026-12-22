'use strict';
// Run by stage-build.sh on trunk's staged site: names every file of code at
// the top of the site by the sha256 of its own content, so each can be cached
// as immutable (ci/check-asset-urls.cjs checks it).
//  1. wasm-bindgen's snippets (snippets/<crate>-<id>/.../p101-codemirror.js)
//     keep their path when their content changes: the <id> is the crate's,
//     not the content's. Each moves to the top as <stem>-<hash>.js, and the
//     JS glue that imports it is pointed at the new name. A snippet that
//     imports another file by a relative path is refused: moving it would
//     break that import.
//  2. trunk's own names (ui-<h>.js, ui-<h>_bg.wasm, base-<h>.css, ...) carry
//     a seahash, of the glue before step 1 rewrote it; each is renamed to
//     <stem>-<sha256/16><ext>, the one scheme the checks verify.
//  3. index.html is pointed at the new names, and every integrity="sha..." in
//     it is computed again from the file it names.
// Usage: node ui/scripts/hash-assets.cjs SITE
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const hash16 = (data) => crypto.createHash('sha256').update(data).digest('hex').slice(0, 16);
// trunk's `<stem>-<hex><ext>`; trunk's Rust pipeline doesn't pad its hex to 16.
const TRUNK_NAME = /^(.+)-[0-9a-f]{1,16}((?:_bg)?\.(?:js|wasm|css|svg))$/;
const RELATIVE_IMPORT = /\b(?:from|import)\s*\(?\s*["']\.\.?\//;

/** Every file under `dir`, relative to it, with / separators. */
function files(dir, rel = '') {
  return fs.readdirSync(path.join(dir, rel), { withFileTypes: true }).flatMap((e) => {
    const r = rel ? `${rel}/${e.name}` : e.name;
    return e.isDirectory() ? files(dir, r) : [r];
  });
}

/** Replaces every `from` in `text` with `to`; returns [text, count]. */
function replaceAll(text, from, to) {
  const parts = text.split(from);
  return [parts.join(to), parts.length - 1];
}

/** @param {string} site */
function hashAssets(site) {
  const at = (rel) => path.join(site, rel);
  let html = fs.readFileSync(at('index.html'), 'utf8');
  const topJs = fs.readdirSync(site).filter((n) => n.endsWith('.js') && fs.statSync(at(n)).isFile());

  // 1. Snippets to the top, under their content's hash.
  const snippets = fs.existsSync(at('snippets')) ? files(at('snippets')).filter((r) => r.endsWith('.js')) : [];
  for (const rel of snippets) {
    const from = `snippets/${rel}`;
    const body = fs.readFileSync(at(from));
    if (RELATIVE_IMPORT.test(body.toString('utf8'))) throw new Error(`${from} imports a relative path; it can't be moved`);
    const to = `${path.basename(rel, '.js')}-${hash16(body)}.js`;
    if (fs.existsSync(at(to))) throw new Error(`${from}: ${to} is already in the site`);
    let refs = 0;
    for (const js of topJs) {
      const [text, n] = replaceAll(fs.readFileSync(at(js), 'utf8'), `./${from}`, `./${to}`);
      if (n > 0) fs.writeFileSync(at(js), text);
      refs += n;
    }
    if (refs === 0) throw new Error(`no JS at the top of the site imports ./${from}`);
    [html] = replaceAll(html, from, to);
    fs.renameSync(at(from), at(to));
  }
  for (const dir of fs.existsSync(at('snippets')) ? [at('snippets')] : []) {
    if (files(dir).length > 0) throw new Error(`snippets/ still holds ${files(dir).join(', ')}`);
    fs.rmSync(dir, { recursive: true });
  }

  // 2. trunk's names to sha256 names.
  for (const name of fs.readdirSync(site)) {
    const m = name.match(TRUNK_NAME);
    if (!m || !fs.statSync(at(name)).isFile()) continue;
    const to = `${m[1]}-${hash16(fs.readFileSync(at(name)))}${m[2]}`;
    if (to === name) continue;
    if (fs.existsSync(at(to))) throw new Error(`${name}: ${to} is already in the site`);
    fs.renameSync(at(name), at(to));
    let n;
    [html, n] = replaceAll(html, name, to);
    if (n === 0) throw new Error(`index.html doesn't name ${name}`);
  }

  // 3. Integrity again, from the files as they are now.
  html = html.replace(/<(?:link|script)\b[^>]*>/g, (tag) => {
    const url = tag.match(/\b(?:href|src)="([^"]+)"/);
    const sri = tag.match(/\bintegrity="(sha256|sha384|sha512)-[^"]*"/);
    if (!url || !sri) return tag;
    const parts = url[1].split(/[?#]/)[0].split('/').filter(Boolean);
    const rel = parts.map((_, k) => parts.slice(k).join('/')).find((r) => fs.existsSync(at(r)) && fs.statSync(at(r)).isFile());
    if (!rel) throw new Error(`index.html: integrity for ${url[1]}, which is not in the site`);
    const digest = crypto.createHash(sri[1]).update(fs.readFileSync(at(rel))).digest('base64');
    return tag.replace(sri[0], `integrity="${sri[1]}-${digest}"`);
  });
  fs.writeFileSync(at('index.html'), html);
}

module.exports = { hashAssets };

if (require.main === module) {
  const site = process.argv[2];
  if (!site) {
    console.error('usage: node ui/scripts/hash-assets.cjs SITE');
    process.exit(2);
  }
  hashAssets(site);
}
