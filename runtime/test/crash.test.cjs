// The crash classifier (runtime/worker/crash.js).  node --test runtime/test/
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { lineKind, errorKind } = require('../worker/crash.js');

test('the runtime\'s fatal lines, and only those', () => {
  assert.strictEqual(lineKind('ERR: Out of memory'), 'oom');
  assert.strictEqual(lineKind('ERR: heap exhausted'), 'oom');
  assert.strictEqual(lineKind('ERR: stack overflow'), 'stack');
  assert.strictEqual(lineKind('ERR: deadlock'), 'exit');
  assert.strictEqual(lineKind('FATAL: something broke'), 'exit');
  assert.strictEqual(lineKind('mhs: uncaught exception: user interrupt'), 'exit');
  for (const l of ['ERR: stack overflow!', 'ERR: my parser failed', 'warning: ERR: stack overflow', 'uncaught exception: x', '*** Exception: boom']) {
    assert.strictEqual(lineKind(l), null, l);
  }
});

test('JavaScript errors out of the runtime', () => {
  assert.strictEqual(errorKind(new RangeError('Maximum call stack size exceeded')), 'stack');
  assert.strictEqual(errorKind('InternalError: too much recursion'), 'stack');
  assert.strictEqual(errorKind(Object.assign(new Error('unreachable'), { name: 'RuntimeError' })), 'trap');
  assert.strictEqual(errorKind(new TypeError('x is undefined')), 'internal');
});
