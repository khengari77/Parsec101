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
 * parse check holding `checker`, and with `editor`, trunk's output in small
 * (trunkOutput) with that CodeMirror snippet; returns its index.html.
 * @param {string} dir @param {string} wasm @param {string} [checker] @param {string | null} [editor]
 */
function stage(dir, wasm, checker = 'checker one', editor = null) {
  const site = path.join(dir, 'site');
  const build = path.join(dir, 'mhs');
  fs.rmSync(site, { recursive: true, force: true });
  fs.mkdirSync(site, { recursive: true });
  fs.mkdirSync(build, { recursive: true });
  fs.writeFileSync(path.join(site, 'index.html'), '<!DOCTYPE html>\n<html>\n  <head>\n    <title>t</title>\n  </head>\n  <body></body>\n</html>\n');
  if (editor != null) trunkOutput(site, editor);
  fs.writeFileSync(path.join(build, 'mhs-embed.js'), '// glue\n');
  fs.writeFileSync(path.join(build, 'mhs-embed.wasm'), wasm);
  const parseCheck = path.join(dir, 'parse_check.wasm');
  fs.writeFileSync(parseCheck, checker);
  const env = { ...process.env, TRUNK_STAGING_DIR: site, P101_BUILD_DIR: build, P101_PARSE_CHECK_WASM: parseCheck };
  execFileSync('bash', [script], { env, stdio: 'pipe' });
  return fs.readFileSync(path.join(site, 'index.html'), 'utf8');
}

const SNIPPET = 'snippets/ui-61ce48900b6d97a6/js/dist/p101-codemirror.js';
const sri = (data) => `sha384-${require('node:crypto').createHash('sha384').update(data).digest('base64')}`;

/**
 * What trunk leaves in the staging folder for the app, in small: the glue,
 * which imports the CodeMirror snippet (whose content is `editor`) by
 * wasm-bindgen's path, the app's wasm, a stylesheet, and index.html's links,
 * with their integrity, and its loader.
 */
function trunkOutput(site, editor) {
  const glue = `import { P101Editor } from './${SNIPPET}';\nexport default function init() {}\n`;
  const files = { [SNIPPET]: editor, 'ui-7f3a2b1c0d9e8f70.js': glue, 'ui-0a1b2c3d4e5f6071_bg.wasm': 'app wasm', 'base-1234567890abcdef.css': 'body {}' };
  for (const [rel, body] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(site, rel)), { recursive: true });
    fs.writeFileSync(path.join(site, rel), body);
  }
  const links = Object.entries(files).map(([rel, body]) => `<link rel="modulepreload" href="/${rel}" integrity="${sri(body)}">`).join('');
  const loader = "<script type=\"module\">import init from '/ui-7f3a2b1c0d9e8f70.js'; await init({ module_or_path: '/ui-0a1b2c3d4e5f6071_bg.wasm' });</script>";
  const html = fs.readFileSync(path.join(site, 'index.html'), 'utf8');
  fs.writeFileSync(path.join(site, 'index.html'), html.replace('</head>', `${loader}${links}</head>`));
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

test("trunk's layout is refused: the CodeMirror snippet's path is the crate's, not its content's", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const site = path.join(dir, 'site');
    stage(dir, 'wasm one');
    trunkOutput(site, 'editor one');
    assert.match(check(site).join('\n'), /p101-codemirror\.js is code the page loads, but its URL carries no hash/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('the CodeMirror snippet and the glue that imports it get new URLs when only the snippet changes', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const site = path.join(dir, 'site');
    const urls = (html) => (html.match(/href="\/[^"]+"/g) || []).sort();
    const one = stage(dir, 'wasm one', 'checker one', 'editor one');
    assert.deepStrictEqual(check(site), []);
    assert.ok(!fs.existsSync(path.join(site, 'snippets')), 'snippets/ is gone');
    const editor = fs.readdirSync(site).find((n) => /^p101-codemirror-[0-9a-f]{16}\.js$/.test(n));
    assert.ok(editor, 'the snippet is at the top, named by its hash');
    const glue = fs.readdirSync(site).find((n) => /^ui-[0-9a-f]{16}\.js$/.test(n)) || '';
    assert.match(fs.readFileSync(path.join(site, glue), 'utf8'), new RegExp(`from '\\./${editor}'`));
    const two = stage(dir, 'wasm one', 'checker one', 'editor two');
    assert.deepStrictEqual(check(site), []);
    const changed = urls(two).filter((u) => !urls(one).includes(u));
    assert.strictEqual(changed.length, 2, `only the snippet and the glue change: ${changed}`);
    assert.ok(changed.some((u) => u.includes('p101-codemirror-')) && changed.some((u) => /\/ui-[0-9a-f]{16}\.js/.test(u)));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('a snippet that imports a relative path is refused, since moving it would break the import', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    assert.throws(() => stage(dir, 'wasm one', 'checker one', "import x from './other.js';"), /imports a relative path/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('_headers caches exactly the hashed files forever, and check-asset-urls refuses a rule that would break that', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p101-stage-'));
  try {
    const site = path.join(dir, 'site');
    stage(dir, 'wasm one', 'checker one', 'editor one');
    const rules = fs.readFileSync(path.join(site, '_headers'), 'utf8');
    assert.match(rules, /^\/ui-[0-9a-f]{16}_bg\.wasm\n {2}! Cache-Control\n {2}Cache-Control: public, max-age=31536000, immutable\n {2}Content-Type: application\/wasm$/m);
    assert.deepStrictEqual(check(site), []);
    const refused = (text, why) => {
      fs.writeFileSync(path.join(site, '_headers'), text);
      assert.match(check(site).join('\n'), why);
    };
    refused(rules.replace('  ! Cache-Control\n', ''), /gets Cache-Control "no-cache, public, max-age=31536000, immutable"/);
    refused(`${rules}/fixtures/*\n  ! Cache-Control\n  Cache-Control: public, max-age=31536000, immutable\n`, /\/fixtures\/.* gets Cache-Control "public, max-age=31536000, immutable", not "no-cache"/);
    refused(rules.replace('  X-Content-Type-Options: nosniff\n', ''), /no X-Content-Type-Options/);
    refused(`${rules}/gone.js\n  X-A: 1\n`, /the rule \/gone\.js matches no file/);
    refused(`${rules}/*\n  Cross-Origin-Embedder-Policy: require-corp\n`, /sets cross-origin-embedder-policy/);
    fs.rmSync(path.join(site, '_headers'));
    assert.match(check(site).join('\n'), /_headers is missing/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
