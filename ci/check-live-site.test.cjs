'use strict';
// ci/check-live-site.cjs against a local server that serves a small site the
// way Cloudflare does with its _headers, and against servers that get one
// thing wrong each.
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { checkLive } = require('./check-live-site.cjs');
const headersFile = require('./headers-file.cjs');
const { siteHeaders } = require('../ui/scripts/site-headers.cjs');

const WASM = 'ui-0123456789abcdef_bg.wasm';
/** @type {Record<string, string>} */
const TYPES = { '.html': 'text/html', '.wasm': 'application/wasm' };

function makeSite() {
  const site = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-live-'));
  fs.writeFileSync(path.join(site, 'index.html'), `<link rel="preload" href="/${WASM}" as="fetch">\n`);
  fs.writeFileSync(path.join(site, WASM), 'wasm bytes');
  fs.writeFileSync(path.join(site, '_headers'), siteHeaders(site));
  return site;
}

/**
 * Serves `site` at / as Cloudflare would; `change` may alter the status,
 * headers or body of a response before it is sent.
 * @param {string} site
 * @param {(p: string, r: {status: number, headers: Record<string, string>, body: Buffer}) => void} [change]
 * @returns {Promise<{url: string, close: () => void}>}
 */
function serve(site, change = () => {}) {
  const rules = headersFile.parse(fs.readFileSync(path.join(site, '_headers'), 'utf8'));
  const server = http.createServer((req, res) => {
    const p = new URL(req.url ?? '/', 'http://x').pathname;
    const rel = p === '/' ? 'index.html' : p.slice(1);
    const file = path.join(site, rel);
    /** @type {{status: number, headers: Record<string, string>, body: Buffer}} */
    let r = { status: 404, headers: {}, body: Buffer.from('') };
    if (rel !== '_headers' && fs.existsSync(file)) {
      const type = TYPES[path.extname(file)] ?? 'application/octet-stream';
      r = { status: 200, headers: headersFile.headersFor(rules, p, type).headers, body: fs.readFileSync(file) };
    }
    change(p, r);
    res.writeHead(r.status, r.headers).end(r.body);
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const addr = /** @type {import('node:net').AddressInfo} */ (server.address());
      resolve({ url: `http://127.0.0.1:${addr.port}/`, close: () => server.close() });
    });
  });
}

/**
 * @param {Parameters<typeof serve>[1]} [change]
 * @returns {Promise<string>}
 */
async function problemsWith(change) {
  const site = makeSite();
  const live = await serve(site, change);
  try {
    return (await checkLive(live.url, site, { wait: 0 })).join('\n');
  } finally {
    live.close();
    fs.rmSync(site, { recursive: true, force: true });
  }
}

test('a site served with its _headers passes', async () => {
  assert.strictEqual(await problemsWith(), '');
});

test('a host that ignores _headers is refused: no immutable, no nosniff', async () => {
  const problems = await problemsWith((p, r) => {
    if (r.status === 200) r.headers = { 'cache-control': headersFile.DEFAULT_CACHE, 'content-type': TYPES[path.extname(p)] ?? 'text/html' };
  });
  assert.match(problems, /_bg\.wasm: Cache-Control "public, max-age=0, must-revalidate", not immutable/);
  assert.match(problems, /X-Content-Type-Options is "null"/);
});

test('an older deploy, a cached index, a wrong wasm type, COEP and an SPA fallback are each refused', async () => {
  assert.match(await problemsWith((p, r) => {
    if (p === '/') r.body = Buffer.from('<p>older</p>');
  }), /not the index\.html of/);
  assert.match(await problemsWith((p, r) => {
    if (p === '/') r.headers['cache-control'] = 'public, max-age=31536000, immutable';
  }), /does not make the browser revalidate it/);
  assert.match(await problemsWith((p, r) => {
    if (p.endsWith('.wasm')) r.headers['content-type'] = 'application/octet-stream';
  }), /not application\/wasm/);
  assert.match(await problemsWith((p, r) => {
    r.headers['cross-origin-embedder-policy'] = 'require-corp';
  }), /sends cross-origin-embedder-policy/);
  assert.match(await problemsWith((p, r) => {
    if (r.status === 404) Object.assign(r, { status: 200, body: Buffer.from('<p>index</p>') });
  }), /ui-0000000000000000_bg\.wasm: 200, not 404/);
});
