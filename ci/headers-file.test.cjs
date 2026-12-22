'use strict';
// ci/headers-file.cjs reads _headers as Cloudflare does: every matching rule
// applies in byte order of its pattern, a header two rules set is joined,
// "! Name" drops what an earlier rule or the default set.
const test = require('node:test');
const assert = require('node:assert');
const { parse, headersFor, DEFAULT_CACHE } = require('./headers-file.cjs');

test('without a rule a path gets the default Cache-Control and its own type', () => {
  assert.deepStrictEqual(headersFor([], '/a.wasm', 'application/wasm').headers, { 'cache-control': DEFAULT_CACHE, 'content-type': 'application/wasm' });
});

test("a rule's header replaces the default", () => {
  const rules = parse('/*\n  Cache-Control: no-cache\n');
  assert.strictEqual(headersFor(rules, '/', 'text/html').headers['cache-control'], 'no-cache');
});

test('two rules setting one header are joined, which is why each hashed rule drops the first', () => {
  const joined = parse('/ui-1.js\n  Cache-Control: immutable\n/*\n  Cache-Control: no-cache\n');
  assert.strictEqual(headersFor(joined, '/ui-1.js', 'text/javascript').headers['cache-control'], 'no-cache, immutable');
  const dropped = parse('/ui-1.js\n  ! Cache-Control\n  Cache-Control: immutable\n/*\n  Cache-Control: no-cache\n');
  assert.strictEqual(headersFor(dropped, '/ui-1.js', 'text/javascript').headers['cache-control'], 'immutable');
  assert.strictEqual(headersFor(dropped, '/other.js', 'text/javascript').headers['cache-control'], 'no-cache');
});

test('* matches across folders and :name one segment', () => {
  const rules = parse('/fixtures/*\n  X-A: 1\n/worker/:h/worker.js\n  X-B: 2\n');
  assert.strictEqual(headersFor(rules, '/fixtures/grammars/json/x.json', 't').headers['x-a'], '1');
  assert.strictEqual(headersFor(rules, '/worker/ab/worker.js', 't').headers['x-b'], '2');
  assert.strictEqual(headersFor(rules, '/worker/a/b/worker.js', 't').headers['x-b'], undefined);
});

test('lines it would not read are refused', () => {
  assert.throws(() => parse('  X-A: 1\n'), /before any pattern/);
  assert.throws(() => parse('/a\n  !X-A\n'), /not "Name: value"/);
  assert.throws(() => parse('/*/*\n  X-A: 1\n'), /more than one \*/);
  assert.throws(() => parse(Array.from({ length: 101 }, (_, i) => `/f${i}\n  X-A: 1\n`).join('')), /101 rules/);
});
