// The JavaScript side of protocol v1 against the shared fixtures, which the
// Rust types in crates/worker-client read too:  node --test runtime/test/
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const path = require('path');
const { checkToWorker, checkFromWorker } = require('../worker/protocol.js');

const dir = path.join(__dirname, '..', 'protocol', 'fixtures');
/** @param {string} sub */
function fixtures(sub) {
  const names = fs.readdirSync(path.join(dir, sub)).filter((n) => n.endsWith('.json')).sort();
  assert.ok(names.length > 0, 'no fixtures in ' + sub);
  return names.map((n) => ({ name: sub + '/' + n, msg: JSON.parse(fs.readFileSync(path.join(dir, sub, n), 'utf8')) }));
}

test('every message to the worker is valid', () => {
  for (const { name, msg } of fixtures('to-worker')) assert.strictEqual(checkToWorker(msg), null, name);
});

test('every message from the worker is valid', () => {
  for (const { name, msg } of fixtures('from-worker')) assert.strictEqual(checkFromWorker(msg), null, name);
});

test('every invalid message is refused as invalid, not as a version mismatch', () => {
  for (const { name, msg } of fixtures('invalid')) {
    const check = name.startsWith('invalid/to-worker-') ? checkToWorker : checkFromWorker;
    const r = check(msg);
    assert.ok(r, name + ' was accepted');
    assert.strictEqual(r.error, 'invalid', name);
  }
});

test('another protocol number is a version mismatch', () => {
  for (const { name, msg } of fixtures('version')) {
    const check = name.startsWith('version/to-worker-') ? checkToWorker : checkFromWorker;
    const r = check(msg);
    assert.ok(r, name + ' was accepted');
    assert.strictEqual(r.error, 'version', name);
  }
});

test('each direction refuses the other direction\'s messages', () => {
  for (const { name, msg } of fixtures('to-worker')) assert.ok(checkFromWorker(msg), name);
  for (const { name, msg } of fixtures('from-worker')) assert.ok(checkToWorker(msg), name);
});

test('fields added later are ignored', () => {
  const ready = fixtures('from-worker').find((f) => f.name.endsWith('ready-extra-field.json'));
  assert.ok(ready);
  assert.strictEqual(checkFromWorker(ready.msg), null);
});
