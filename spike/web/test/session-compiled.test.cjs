// Checks the early `compiled` callback of MhsSession.run against a fake REPL
// that behaves like MicroHs's at the level the session sees: it echoes each
// line it reads, and prints errors for a bad import and harness output for
// `Harness.main`. No wasm needed:  node --test spike/web/test/
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { MhsSession } = require('../mhs-session.js');

/**
 * @param {any} session
 * @param {string[]} log
 * @returns {any}
 */
function fakeModule(session, log) {
  /** @type {number[]} */
  let buf = [];
  /** @type {Record<string, string>} */
  const files = {};
  return {
    FS: {
      mkdirTree() {},
      writeFile(p, d) { files[p] = d; },
    },
    _set_input_char(b) {
      if (b !== 10) { buf.push(b); return; }
      const line = Buffer.from(buf).toString('utf8');
      buf = [];
      // Answer on a later tick, as the real REPL does.
      setTimeout(() => {
        log.push(line);
        session.onLine('mhs> ' + line);
        if (line === 'import Harness' && /BROKEN/.test(files['UserParser.hs'])) {
          session.onLine('"UserParser.hs": line 3, col 1: error: parse error');
        } else if (line === 'Harness.main') {
          // The real harness wraps its JSON in markers that carry the nonce
          // the session wrote for this run.
          const entry = Object.entries(files).find(([p]) => p.endsWith('ex/nonce'));
          const nonce = entry ? entry[1] : '';
          session.onLine('@@BEGIN' + nonce + '@@{"ok":true}@@END' + nonce + '@@');
        }
      }, 1);
    },
  };
}

function newSession() {
  const s = new MhsSession();
  /** @type {string[]} */
  const log = [];
  s.attach(fakeModule(s, log));
  return { s, log };
}

test('reports a successful compile before the harness runs', async () => {
  const { s, log } = newSession();
  /** @type {any[]} */
  const seen = [];
  const r = await s.run({ source: 'module UserParser where', examples: ['a'] }, (ok) => seen.push([ok, log.slice()]));
  assert.strictEqual(r.phase, 'run');
  assert.deepStrictEqual(seen.map((x) => x[0]), [true]);
  assert.ok(!seen[0][1].includes('Harness.main'), 'called before Harness.main was typed');
});

test('reports a failed compile', async () => {
  const { s } = newSession();
  /** @type {any[]} */
  const seen = [];
  const r = await s.run({ source: 'BROKEN', examples: ['a'] }, (ok) => seen.push(ok));
  assert.strictEqual(r.phase, 'compile');
  assert.deepStrictEqual(seen, [false]);
});

test('is not called when only the examples changed', async () => {
  const { s } = newSession();
  /** @type {any[]} */
  const seen = [];
  await s.run({ source: 'module UserParser where', examples: ['a'] }, (ok) => seen.push(ok));
  await s.run({ source: 'module UserParser where', examples: ['b'] }, (ok) => seen.push(ok));
  assert.deepStrictEqual(seen, [true]);
});

test('recompiles and reports again after a failed compile of the same source', async () => {
  const { s } = newSession();
  /** @type {any[]} */
  const seen = [];
  await s.run({ source: 'BROKEN', examples: ['a'] }, (ok) => seen.push(ok));
  await s.run({ source: 'BROKEN', examples: ['b'] }, (ok) => seen.push(ok));
  assert.deepStrictEqual(seen, [false, false]);
});

test('works without a callback, as the Phase 0 callers use it', async () => {
  const { s } = newSession();
  const r = await s.run({ source: 'module UserParser where', examples: ['a'] });
  assert.strictEqual(r.json, '{"ok":true}');
});
