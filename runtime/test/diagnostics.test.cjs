// Compile verdicts and diagnostics from what the real MicroHs REPL printed
// (copied from the web build at the pinned commit).  node --test runtime/test/
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { compileVerdict } = require('../worker/diagnostics.js');

test('a successful import', () => {
  assert.deepStrictEqual(compileVerdict(['mhs> import Harness', 'loaded UserParser (./UserParser.hs)', 'loaded Harness (./Harness.hs)']), { ok: true, diagnostics: [] });
});

test('a syntax error keeps its found and expected lines', () => {
  const v = compileVerdict(['mhs> import Harness', './UserParser.hs:6:1: error: syntax', '    found:    ;', '    expected: QSymOper -> , -']);
  assert.deepStrictEqual(v, { ok: false, diagnostics: [{ line: 6, column: 1, message: 'syntax\n    found:    ;\n    expected: QSymOper -> , -' }] });
});

test('a type error', () => {
  const v = compileVerdict(['mhs> import Harness', './UserParser.hs:6:10: error: type mismatch', '    expected: ParsecT [Char] () Identity Int', '    actual:   ParsecT [Char] () Identity [a]']);
  assert.strictEqual(v.ok, false);
  assert.deepStrictEqual([v.diagnostics[0].line, v.diagnostics[0].column], [6, 10]);
  assert.match(v.diagnostics[0].message, /^type mismatch\n {4}expected/);
});

test('an undefined name', () => {
  assert.deepStrictEqual(compileVerdict(['mhs> import Harness', './UserParser.hs:5:16: error: undefined value: dig']).diagnostics,
    [{ line: 5, column: 16, message: 'undefined value: dig' }]);
});

test('a missing module, with its search path', () => {
  const v = compileVerdict(['mhs> import Harness', './UserParser.hs:5:8: error: Module not found: Nowhere.At.All', 'search path=["."]', 'package path=["/x/mhs-0.18.2.0"]']);
  assert.deepStrictEqual([v.diagnostics.length, v.diagnostics[0].line, v.diagnostics[0].column], [1, 5, 8]);
  assert.match(v.diagnostics[0].message, /^Module not found: Nowhere.At.All\nsearch path/);
});

test('an error in another file names the file and has no position', () => {
  const v = compileVerdict(['./Harness.hs:3:4: error: undefined value: parser']);
  assert.deepStrictEqual(v.diagnostics, [{ line: null, column: null, message: 'Harness.hs:3:4: undefined value: parser' }]);
});

test('errors without a location, and an interrupted import', () => {
  assert.deepStrictEqual(compileVerdict(['mhs: error: cannot open']).diagnostics, [{ line: null, column: null, message: 'cannot open' }]);
  assert.deepStrictEqual(compileVerdict(['mhs> import Harness', '*** Exception: user interrupt']).diagnostics, [{ line: null, column: null, message: 'user interrupt' }]);
});

test('colour codes are removed', () => {
  assert.deepStrictEqual(compileVerdict(['\x1b[31m./UserParser.hs:2:3: error: syntax\x1b[0m']).diagnostics, [{ line: 2, column: 3, message: 'syntax' }]);
});

test('two errors', () => {
  const v = compileVerdict(['./UserParser.hs:2:3: error: a', './UserParser.hs:4:5: error: b']);
  assert.deepStrictEqual(v.diagnostics.map((d) => d.line), [2, 4]);
});
