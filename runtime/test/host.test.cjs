'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { glueRequire } = require('../node/host.cjs');

test('the MicroHs glue gets fs and crypto from the test host', () => {
  assert.strictEqual(glueRequire('node:fs'), require('node:fs'));
  assert.strictEqual(glueRequire('node:crypto'), require('node:crypto'));
});

test('the MicroHs glue cannot run programs on the test machine', () => {
  for (const name of ['node:child_process', 'child_process', 'ws', 'node:net', 'node:worker_threads']) {
    assert.throws(() => glueRequire(name), /does not give the MicroHs runtime/, name);
  }
});
