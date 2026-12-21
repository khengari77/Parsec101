'use strict';
// stage-build.sh on a stand-in for trunk's staging folder and a stand-in
// MicroHs build and parse check: the worker, build, harness and parse-check
// URLs it writes into index.html carry their content hashes
// (ci/check-asset-urls.cjs), and they change when the content does.
const test = require('node:test');
const assert = require('node:assert');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { check } = require('../../ci/check-asset-urls.cjs');

const script = path.join(__dirname, 'stage-build.sh');

/**
 * Stages a site with a stand-in build whose wasm holds `wasm`, and a stand-in
 * parse check holding `checker`; returns its index.html.
 */
function stage(dir, wasm, checker = 'checker one') {
  const site = path.join(dir, 'site');
  const build = path.join(dir, 'mhs');
  fs.rmSync(site, { recursive: true, force: true });
  fs.mkdirSync(site, { recursive: true });
  fs.mkdirSync(build, { recursive: true });
  fs.writeFileSync(path.join(site, 'index.html'), '<!DOCTYPE html>\n<html>\n  <head>\n    <title>t</title>\n  </head>\n  <body></body>\n</html>\n');
  fs.writeFileSync(path.join(build, 'mhs-embed.js'), '// glue\n');
  fs.writeFileSync(path.join(build, 'mhs-embed.wasm'), wasm);
  const parseCheck = path.join(dir, 'parse_check.wasm');
  fs.writeFileSync(parseCheck, checker);
  const env = { ...process.env, TRUNK_STAGING_DIR: site, P101_BUILD_DIR: build, P101_PARSE_CHECK_WASM: parseCheck };
  execFileSync('bash', [script], { env, stdio: 'pipe' });
  return fs.readFileSync(path.join(site, 'index.html'), 'utf8');
}

const metas = (html) => html.match(/<meta name="p101-[a-z-]+" content="[^"]*"/g);

test('the worker, the MicroHs build, the harness and the parse check are served at URLs with their content hashes', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    stage(dir, 'wasm one');
    assert.deepStrictEqual(check(path.join(dir, 'site')), []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a new MicroHs build gets a new build URL, and the other URLs stay', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const [worker1, build1, harness1, check1] = metas(stage(dir, 'wasm one')) || [];
    const [worker2, build2, harness2, check2] = metas(stage(dir, 'wasm two')) || [];
    assert.ok(build1 && build2, 'index.html names the build');
    assert.notStrictEqual(build1, build2);
    assert.strictEqual(worker1, worker2);
    assert.strictEqual(harness1, harness2);
    assert.strictEqual(check1, check2);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a new parse check gets a new URL, and the other URLs stay', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const before = metas(stage(dir, 'wasm one', 'checker one')) || [];
    const after = metas(stage(dir, 'wasm one', 'checker two')) || [];
    assert.match(before[3] || '', /p101-parse-check/);
    assert.notStrictEqual(before[3], after[3]);
    assert.deepStrictEqual(before.slice(0, 3), after.slice(0, 3));
    assert.deepStrictEqual(check(path.join(dir, 'site')), []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a site without the parse check is refused', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const site = path.join(dir, 'site');
    const html = stage(dir, 'wasm one');
    fs.writeFileSync(path.join(site, 'index.html'), html.replace(/<meta name="p101-parse-check"[^>]*>/, ''));
    assert.match(check(site).join('\n'), /p101-parse-check"> is missing/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
