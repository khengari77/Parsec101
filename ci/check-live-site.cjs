'use strict';
// node ci/check-live-site.cjs URL SITE_DIR
//
// After a deploy: the site at URL (P101_SITE_URL, ending in /) is the one in
// SITE_DIR, and the host sends the headers the site needs. Checks:
// - URL itself: 200, the same index.html as SITE_DIR's, Cache-Control that
//   makes the browser revalidate (no-cache, or max-age=0), never immutable;
// - the app's wasm, named in that index.html: 200, the same bytes as
//   SITE_DIR's, Cache-Control immutable, Content-Type application/wasm;
// - every response: X-Content-Type-Options nosniff, no COOP/COEP;
// - _headers and a hashed name with no file: 404, not index.html.
// A new deploy can take a few seconds to reach every edge, so the index is
// fetched again (up to --wait seconds, default 60) until it matches.
const fs = require('node:fs');
const path = require('node:path');

const IMMUTABLE = /\bimmutable\b/;
const REVALIDATES = /\bno-cache\b|\bmax-age=0\b/;

/**
 * @param {string} url
 * @returns {Promise<{status: number, headers: Headers, body: Buffer}>}
 */
async function get(url) {
  const res = await fetch(url, { redirect: 'manual', headers: { 'cache-control': 'no-cache' } });
  return { status: res.status, headers: res.headers, body: Buffer.from(await res.arrayBuffer()) };
}

/**
 * @param {string} what
 * @param {{status: number, headers: Headers}} res
 * @returns {string[]}
 */
function common(what, res) {
  const problems = [];
  if (res.headers.get('x-content-type-options') !== 'nosniff') {
    problems.push(`${what}: X-Content-Type-Options is "${res.headers.get('x-content-type-options')}", not "nosniff"`);
  }
  for (const name of ['cross-origin-opener-policy', 'cross-origin-embedder-policy']) {
    if (res.headers.has(name)) problems.push(`${what}: sends ${name} (the app does not want cross-origin isolation)`);
  }
  return problems;
}

/**
 * @param {string} base the site's URL, ending in /
 * @param {string} site the checked release site that was deployed
 * @param {{wait?: number, log?: (line: string) => void}} [options]
 * @returns {Promise<string[]>} the problems; empty when the live site is right
 */
async function checkLive(base, site, options = {}) {
  const wait = options.wait ?? 60;
  const log = options.log ?? (() => {});
  if (!/^https?:\/\/[^/]+(\/[^?#]*)?\/$/.test(base)) return [`${base} must be an http(s) URL ending in /`];
  const html = fs.readFileSync(path.join(site, 'index.html'));
  const wasm = /["'](?:[^"']*\/)?(ui-[0-9a-f]{16}_bg\.wasm)["']/.exec(html.toString('utf8'));
  if (!wasm) return [`${site}/index.html names no ui-<hash>_bg.wasm`];

  const started = Date.now();
  let index = await get(base);
  while (!(index.status === 200 && index.body.equals(html)) && Date.now() - started < wait * 1000) {
    log(`${base}: ${index.status}, ${index.status === 200 ? 'another index.html' : 'not 200'}; again in 5 s`);
    await new Promise((resolve) => {
      setTimeout(resolve, 5000);
    });
    index = await get(base);
  }
  const problems = [];
  if (index.status !== 200) {
    problems.push(`${base}: ${index.status}, not 200`);
  } else if (!index.body.equals(html)) {
    problems.push(`${base}: not the index.html of ${site} after ${wait} s (an older deploy, or another site)`);
  }
  const indexCache = index.headers.get('cache-control') ?? '';
  if (!REVALIDATES.test(indexCache) || IMMUTABLE.test(indexCache)) {
    problems.push(`${base}: Cache-Control "${indexCache}" does not make the browser revalidate it`);
  }
  problems.push(...common(base, index));

  const wasmUrl = new URL(wasm[1], base).href;
  const asset = await get(wasmUrl);
  if (asset.status !== 200) {
    problems.push(`${wasmUrl}: ${asset.status}, not 200`);
  } else if (!asset.body.equals(fs.readFileSync(path.join(site, wasm[1])))) {
    problems.push(`${wasmUrl}: not the bytes of ${site}/${wasm[1]}`);
  }
  if (!IMMUTABLE.test(asset.headers.get('cache-control') ?? '')) {
    problems.push(`${wasmUrl}: Cache-Control "${asset.headers.get('cache-control')}", not immutable`);
  }
  if (asset.headers.get('content-type') !== 'application/wasm') {
    problems.push(`${wasmUrl}: Content-Type "${asset.headers.get('content-type')}", not application/wasm`);
  }
  problems.push(...common(wasmUrl, asset));

  for (const missing of ['_headers', 'ui-0000000000000000_bg.wasm']) {
    const url = new URL(missing, base).href;
    const res = await get(url);
    if (res.status !== 404) problems.push(`${url}: ${res.status}, not 404`);
  }
  return problems;
}

module.exports = { checkLive };

if (require.main === module) {
  const args = process.argv.slice(2);
  const at = args.indexOf('--wait');
  const wait = at >= 0 ? Number(args.splice(at, 2)[1]) : 60;
  if (args.length !== 2 || !Number.isFinite(wait)) {
    console.error('usage: node ci/check-live-site.cjs URL SITE_DIR [--wait SECONDS]');
    process.exit(2);
  }
  checkLive(args[0], args[1], { wait, log: (line) => console.log(line) }).then(
    (problems) => {
      for (const p of problems) console.error(`::error::${p}`);
      if (problems.length > 0) process.exit(1);
      console.log(`${args[0]}: the deployed index.html and wasm, revalidated and immutable, nosniff, real 404s`);
    },
    (err) => {
      console.error(`::error::${args[0]}: ${err.message}`);
      process.exit(1);
    },
  );
}
