'use strict';
// Writes SITE/_headers, the cache and type rules for a host that reads that
// file (Cloudflare; ci/headers-file.cjs reads it the same way), from the
// files stage-build.sh and hash-assets.cjs staged:
//  - /* : no-cache, so index.html, fixtures/, THIRD_PARTY_NOTICES.txt and
//    anything else without a hash in its URL is revalidated on every load
//    (a 304 from its ETag). If index.html were cached across a deploy, it
//    would name files the deploy removed. And nosniff, since every file is
//    served with its real type. No COOP/COEP: the app needs no
//    cross-origin isolation, and they would block nothing it loads anyway.
//  - one rule per file whose URL carries its content hash (worker/<h>/,
//    build/<h>/, build/<stem>.<h>.<ext>, <stem>-<h><ext> at the top): drops
//    the no-cache and caches it for a year, immutable. A pattern per file,
//    not per folder, so no two rules set Cache-Control on one path (Cloudflare
//    would join them with a comma).
//  - .wasm: application/wasm, which WebAssembly.instantiateStreaming needs.
// The file is written from the shapes of the names; ci/check-asset-urls.cjs
// verifies each hash against the content and each path's rules.
// Usage: node ui/scripts/site-headers.cjs SITE
const fs = require('node:fs');
const path = require('node:path');

const IMMUTABLE = 'public, max-age=31536000, immutable';
const HASHED = [
  /^(worker|build)\/[0-9a-f]{16}\/[^/]+$/,
  /^build\/[^/]+\.[0-9a-f]{16}\.[a-z0-9.]+$/,
  /^[^/]+-[0-9a-f]{16}(?:_bg)?\.[a-z0-9]+$/,
];

/** Every file under `dir`, relative to it, with / separators. */
function files(dir, rel = '') {
  return fs.readdirSync(path.join(dir, rel), { withFileTypes: true }).flatMap((e) => {
    const r = rel ? `${rel}/${e.name}` : e.name;
    return e.isDirectory() ? files(dir, r) : [r];
  });
}

/** The text of the `_headers` file for the staged site in `site`. */
function siteHeaders(site) {
  const lines = [
    '# Written by ui/scripts/site-headers.cjs from the staged files; do not edit.',
    '# Hosts that read _headers (Cloudflare) apply every matching rule.',
    '/*',
    '  Cache-Control: no-cache',
    '  X-Content-Type-Options: nosniff',
  ];
  for (const rel of files(site).filter((r) => HASHED.some((re) => re.test(r))).sort()) {
    if (!/^[A-Za-z0-9._/-]+$/.test(rel)) throw new Error(`site-headers: ${rel} has a character a _headers pattern can't take as it is`);
    lines.push(`/${rel}`, '  ! Cache-Control', `  Cache-Control: ${IMMUTABLE}`);
    if (rel.endsWith('.wasm')) lines.push('  Content-Type: application/wasm');
  }
  return `${lines.join('\n')}\n`;
}

module.exports = { siteHeaders, IMMUTABLE };

if (require.main === module) {
  const site = process.argv[2];
  if (!site) {
    console.error('usage: node ui/scripts/site-headers.cjs SITE');
    process.exit(2);
  }
  fs.writeFileSync(path.join(site, '_headers'), siteHeaders(site));
}
