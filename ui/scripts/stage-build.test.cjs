'use strict';
// stage-build.sh on a stand-in for trunk's staging folder and a stand-in
// MicroHs build: the worker, build and harness URLs it writes into index.html
// carry their content hashes (ci/check-asset-urls.cjs), and they change when
// the content does.
const test = require('node:test');
const assert = require('node:assert');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { check } = require('../../ci/check-asset-urls.cjs');

const script = path.join(__dirname, 'stage-build.sh');

/** Stages a site with a stand-in build whose wasm holds `wasm`; returns its index.html. */
function stage(dir, wasm) {
  const site = path.join(dir, 'site');
  const build = path.join(dir, 'mhs');
  fs.rmSync(site, { recursive: true, force: true });
  fs.mkdirSync(site, { recursive: true });
  fs.mkdirSync(build, { recursive: true });
  fs.writeFileSync(path.join(site, 'index.html'), '<!DOCTYPE html>\n<html>\n  <head>\n    <title>t</title>\n  </head>\n  <body></body>\n</html>\n');
  fs.writeFileSync(path.join(build, 'mhs-embed.js'), '// glue\n');
  fs.writeFileSync(path.join(build, 'mhs-embed.wasm'), wasm);
  execFileSync('bash', [script], { env: { ...process.env, TRUNK_STAGING_DIR: site, P101_BUILD_DIR: build }, stdio: 'pipe' });
  return fs.readFileSync(path.join(site, 'index.html'), 'utf8');
}

const metas = (html) => html.match(/<meta name="p101-[a-z]+" content="[^"]*"/g);

test('the worker, the MicroHs build and the harness are served at URLs with their content hashes', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    stage(dir, 'wasm one');
    assert.deepStrictEqual(check(path.join(dir, 'site')), []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a new MicroHs build gets a new build URL, and the worker and harness URLs stay', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const [worker1, build1, harness1] = metas(stage(dir, 'wasm one')) || [];
    const [worker2, build2, harness2] = metas(stage(dir, 'wasm two')) || [];
    assert.ok(build1 && build2, 'index.html names the build');
    assert.notStrictEqual(build1, build2);
    assert.strictEqual(worker1, worker2);
    assert.strictEqual(harness1, harness2);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
