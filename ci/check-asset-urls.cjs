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
// Usage: node ci/check-asset-urls.cjs SITE
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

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

  const expected = { worker: [urls.worker.hash], build: [urls.build.hash, path.basename(urls.harness.url), path.basename(urls['parse-check'].url)] };
  for (const [dir, keep] of Object.entries(expected)) {
    for (const extra of fs.readdirSync(path.join(site, dir)).filter((n) => !keep.includes(n))) {
      problems.push(`${dir}/${extra} is served but no hashed URL names it`);
    }
  }
  return problems;
}

module.exports = { check, fileHash, folderHash };

if (require.main === module) {
  const site = process.argv[2];
  if (!site) {
    console.error('usage: node ci/check-asset-urls.cjs SITE');
    process.exit(2);
  }
  const problems = check(site);
  for (const p of problems) console.log(`::error::${site}: ${p}`);
  if (problems.length > 0) process.exit(1);
  console.log(`asset URLs in ${site}: worker, MicroHs build, harness and parse check carry their content hashes`);
}
