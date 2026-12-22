'use strict';
// Checks that a staged site (ui/scripts/stage-build.sh) names the worker, the
// MicroHs build, the harness and the parse check by URLs that carry a hash of
// their content, so a browser that cached an older deploy can't pair it with
// a newer page:
//  - index.html has <meta name="p101-worker" content="worker/<hash>/worker.js">,
//    <meta name="p101-build" content="build/<hash>/">,
//    <meta name="p101-harness" content="build/Harness.<hash>.hs.txt"> and
//    <meta name="p101-parse-check" content="build/parse-check.<hash>.wasm">
//  - a folder's <hash> is the hash of its files (folderHash), and a file's is
//    the hash of the file (fileHash)
//  - the worker folder has every script worker.js loads with importScripts,
//    and the build folder has mhs-embed.js and mhs-embed.wasm
//  - worker/ and build/ hold nothing else, so no unhashed copy is served
//  - every other JS, wasm, CSS and SVG file is at the top of the site, named
//    <stem>-<hash><ext> by its own content (ui/scripts/hash-assets.cjs), and
//    nothing else in the site is code a page loads. Only fixtures/ (data,
//    revalidated on every load) is exempt. A name that merely looks hashed,
//    such as wasm-bindgen's snippets/<crate>-<id>/, doesn't count: the hash
//    must be the content's, so the file can be cached as immutable
//  - every integrity="sha..." in index.html matches its file
//  - _headers (ui/scripts/site-headers.cjs), read as Cloudflare reads it
//    (ci/headers-file.cjs), gives each served path exactly one Cache-Control:
//    "public, max-age=31536000, immutable" if its URL carries its content
//    hash, else "no-cache"; .wasm is application/wasm; every path is nosniff;
//    there is no COOP/COEP (the app needs no cross-origin isolation), no CSP
//    header if index.html has a CSP <meta>, and no rule that matches nothing
// contentHashed(site) lists the files whose URLs carry their content hashes:
// the ones a host may cache forever (ui/scripts/site-headers.cjs).
// Usage: node ci/check-asset-urls.cjs SITE
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const headersFile = require('./headers-file.cjs');

const sha256 = (data) => crypto.createHash('sha256').update(data).digest('hex');

/** The first 16 hex digits of the file's sha256. */
function fileHash(file) {
  return sha256(fs.readFileSync(file)).slice(0, 16);
}

/**
 * The first 16 hex digits of the sha256 of `sha256sum *` run in the folder:
 * one line per file, in name order, with its sha256 and its name.
 */
function folderHash(dir) {
  const names = fs.readdirSync(dir).sort();
  return sha256(names.map((n) => `${sha256(fs.readFileSync(path.join(dir, n)))}  ${n}\n`).join('')).slice(0, 16);
}

/** `<stem>-<hash><ext>` at the top of the site, `_bg` kept in <ext>. */
const TOP_HASHED = /^([^/]+)-([0-9a-f]{16})((?:_bg)?\.[a-z0-9]+)$/;
/** Code and styles a page loads: these need a content-hashed URL. */
const CODE = /\.(js|mjs|wasm|css)$/;
/** Paths that are always revalidated, and hold only data the app fetches. */
const EXEMPT = ['fixtures/'];

/** Every file under `dir`, as paths relative to it with / separators. */
function files(dir, rel = '') {
  return fs.readdirSync(path.join(dir, rel), { withFileTypes: true }).flatMap((e) => {
    const r = rel ? `${rel}/${e.name}` : e.name;
    return e.isDirectory() ? files(dir, r) : [r];
  });
}

/** The file a URL in index.html names: its path with the public URL taken off. */
function resolveUrl(site, url) {
  const parts = url.split(/[?#]/)[0].split('/').filter(Boolean);
  for (let k = 0; k < parts.length; k++) {
    const rel = parts.slice(k).join('/');
    if (fs.existsSync(path.join(site, rel)) && fs.statSync(path.join(site, rel)).isFile()) return rel;
  }
  return null;
}

/** [tag, url, algorithm, digest] for each tag in `html` with an integrity attribute. */
function integrities(html) {
  const found = [];
  for (const tag of html.match(/<(?:link|script)\b[^>]*>/g) || []) {
    const attr = tag.match(/\bintegrity="(sha256|sha384|sha512)-([^"]+)"/);
    const url = tag.match(/\b(?:href|src)="([^"]+)"/);
    if (attr && url) found.push([tag, url[1], attr[1], attr[2]]);
  }
  return found;
}

/** The SRI digest (base64) of `file` with `algorithm`. */
function sri(file, algorithm) {
  return crypto.createHash(algorithm).update(fs.readFileSync(file)).digest('base64');
}

/** The content of index.html's <meta name="p101-NAME">, or null. */
function meta(html, name) {
  const m = html.match(new RegExp(`<meta name="p101-${name}" content="([^"]*)"`));
  return m ? m[1] : null;
}

/** What is wrong with the staged site in `site`, as messages; [] if nothing. */
function check(site) {
  const problems = [];
  const html = fs.readFileSync(path.join(site, 'index.html'), 'utf8');
  const urls = {};
  const shapes = {
    worker: /^worker\/([0-9a-f]{16})\/worker\.js$/,
    build: /^build\/([0-9a-f]{16})\/$/,
    harness: /^build\/Harness\.([0-9a-f]{16})\.hs\.txt$/,
    'parse-check': /^build\/parse-check\.([0-9a-f]{16})\.wasm$/,
  };
  for (const [name, shape] of Object.entries(shapes)) {
    const url = meta(html, name);
    const m = url == null ? null : url.match(shape);
    if (!m) problems.push(`index.html: <meta name="p101-${name}"> is ${url == null ? 'missing' : `"${url}"`}, not like ${shape}`);
    else urls[name] = { url, hash: m[1] };
  }
  if (problems.length > 0) return problems;

  const workerDir = path.join(site, 'worker', urls.worker.hash);
  const buildDir = path.join(site, 'build', urls.build.hash);
  const harness = path.join(site, urls.harness.url);
  const parseCheck = path.join(site, urls['parse-check'].url);
  for (const f of [path.join(workerDir, 'worker.js'), path.join(buildDir, 'mhs-embed.js'), path.join(buildDir, 'mhs-embed.wasm'), harness, parseCheck]) {
    if (!fs.existsSync(f)) problems.push(`${path.relative(site, f)} is missing`);
  }
  if (problems.length > 0) return problems;

  const loaded = fs.readFileSync(path.join(workerDir, 'worker.js'), 'utf8').match(/importScripts\(([^)]*)\)/);
  for (const name of (loaded ? loaded[1] : '').match(/'[^']+'/g) || []) {
    if (!fs.existsSync(path.join(workerDir, name.slice(1, -1)))) problems.push(`worker.js loads ${name}, which is not in worker/${urls.worker.hash}/`);
  }
  if (folderHash(workerDir) !== urls.worker.hash) problems.push(`worker/${urls.worker.hash}/ holds files whose hash is ${folderHash(workerDir)}`);
  if (folderHash(buildDir) !== urls.build.hash) problems.push(`build/${urls.build.hash}/ holds files whose hash is ${folderHash(buildDir)}`);
  for (const name of ['harness', 'parse-check']) {
    const file = path.join(site, urls[name].url);
    if (fileHash(file) !== urls[name].hash) problems.push(`${urls[name].url} has the hash ${fileHash(file)}`);
  }

  const hashed = new Set(contentHashed(site, urls));
  for (const rel of files(site)) {
    const top = rel.match(TOP_HASHED);
    if (top && !rel.includes('/') && fileHash(path.join(site, rel)) !== top[2]) {
      problems.push(`${rel} is named by the hash ${top[2]}, but its content's is ${fileHash(path.join(site, rel))}`);
    } else if (CODE.test(rel) && !hashed.has(rel) && !EXEMPT.some((p) => rel.startsWith(p))) {
      problems.push(`${rel} is code the page loads, but its URL carries no hash of its content, so a browser can pair it with another deploy's files`);
    }
  }
  for (const [, url, algorithm, digest] of integrities(html)) {
    const rel = resolveUrl(site, url);
    if (rel == null) problems.push(`index.html: integrity for ${url}, which is not in the site`);
    else if (sri(path.join(site, rel), algorithm) !== digest) problems.push(`index.html: the integrity for ${url} doesn't match ${rel}`);
  }

  problems.push(...checkHeaders(site, hashed, html));

  const expected = { worker: [urls.worker.hash], build: [urls.build.hash, path.basename(urls.harness.url), path.basename(urls['parse-check'].url)] };
  for (const [dir, keep] of Object.entries(expected)) {
    for (const extra of fs.readdirSync(path.join(site, dir)).filter((n) => !keep.includes(n))) {
      problems.push(`${dir}/${extra} is served but no hashed URL names it`);
    }
  }
  return problems;
}

const IMMUTABLE = 'public, max-age=31536000, immutable';
/** The Content-Type a host infers from the extension, for the types we ship. */
const TYPES = {
  html: 'text/html', js: 'text/javascript', mjs: 'text/javascript', wasm: 'application/wasm', css: 'text/css',
  json: 'application/json', txt: 'text/plain', svg: 'image/svg+xml',
};

/**
 * What is wrong with the site's _headers, for the files in `hashed` (cached
 * forever) and every other file (revalidated).
 * @param {string} site @param {Set<string>} hashed @param {string} html
 */
function checkHeaders(site, hashed, html) {
  const problems = [];
  const file = path.join(site, '_headers');
  if (!fs.existsSync(file)) return ['_headers is missing (ui/scripts/site-headers.cjs)'];
  let rules;
  try {
    rules = headersFile.parse(fs.readFileSync(file, 'utf8'));
  } catch (e) {
    return [String(/** @type {Error} */ (e).message)];
  }
  const used = new Set();
  const served = files(site).filter((r) => r !== '_headers');
  const paths = served.map((rel) => [`/${rel}`, rel]);
  if (served.includes('index.html')) paths.push(['/', 'index.html']);
  for (const [urlPath, rel] of paths) {
    const ext = rel.slice(rel.lastIndexOf('.') + 1);
    const { headers, matched } = headersFile.headersFor(rules, urlPath, TYPES[ext] || 'application/octet-stream');
    matched.forEach((p) => used.add(p));
    const want = hashed.has(rel) ? IMMUTABLE : 'no-cache';
    if (headers['cache-control'] !== want) problems.push(`_headers: ${urlPath} gets Cache-Control "${headers['cache-control']}", not "${want}" (rules ${matched.join(', ')})`);
    if (ext === 'wasm' && headers['content-type'] !== 'application/wasm') problems.push(`_headers: ${urlPath} gets Content-Type "${headers['content-type']}"`);
    if (headers['x-content-type-options'] !== 'nosniff') problems.push(`_headers: ${urlPath} has no X-Content-Type-Options: nosniff`);
    for (const name of ['cross-origin-opener-policy', 'cross-origin-embedder-policy']) {
      if (headers[name] != null) problems.push(`_headers: ${urlPath} sets ${name}, which the app doesn't need`);
    }
    if (headers['content-security-policy'] != null && /http-equiv="Content-Security-Policy"/i.test(html)) {
      problems.push(`_headers: ${urlPath} sets a CSP header, and index.html has a CSP <meta>; keep it in one place`);
    }
  }
  for (const rule of rules) if (!used.has(rule.pattern)) problems.push(`_headers: the rule ${rule.pattern} matches no file`);
  return problems;
}

/**
 * The files of the staged site whose URLs carry a hash of their content
 * (each checked): the worker and build folders, the harness, the parse check,
 * and the <stem>-<hash><ext> files at the top. `urls` is check()'s; without
 * it they are read from index.html.
 * @param {string} site
 * @param {Record<string, {url: string, hash: string}>} [urls]
 */
function contentHashed(site, urls) {
  if (!urls) {
    const html = fs.readFileSync(path.join(site, 'index.html'), 'utf8');
    urls = {};
    for (const name of ['worker', 'build', 'harness', 'parse-check']) {
      const url = meta(html, name);
      const m = url && url.match(/([0-9a-f]{16})/);
      if (m) urls[name] = { url, hash: m[1] };
    }
  }
  const hashed = [];
  for (const dir of ['worker', 'build']) {
    const u = urls[dir];
    const d = u && path.join(site, dir, u.hash);
    if (d && fs.existsSync(d) && folderHash(d) === u.hash) hashed.push(...fs.readdirSync(d).map((n) => `${dir}/${u.hash}/${n}`));
  }
  for (const name of ['harness', 'parse-check']) {
    const u = urls[name];
    if (u && fs.existsSync(path.join(site, u.url)) && fileHash(path.join(site, u.url)) === u.hash) hashed.push(u.url);
  }
  for (const rel of fs.readdirSync(site)) {
    const top = rel.match(TOP_HASHED);
    if (top && fs.statSync(path.join(site, rel)).isFile() && fileHash(path.join(site, rel)) === top[2]) hashed.push(rel);
  }
  return hashed.sort();
}

module.exports = { check, checkHeaders, contentHashed, fileHash, folderHash, files, integrities, resolveUrl, sri };

if (require.main === module) {
  const site = process.argv[2];
  if (!site) {
    console.error('usage: node ci/check-asset-urls.cjs SITE');
    process.exit(2);
  }
  const problems = check(site);
  for (const p of problems) console.log(`::error::${site}: ${p}`);
  if (problems.length > 0) process.exit(1);
  console.log(`asset URLs in ${site}: every file of code carries its content hash, every integrity matches, and _headers caches exactly those forever`);
}
