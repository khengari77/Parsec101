// The source guard (runtime/worker/guard.js).  node --test runtime/test/
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const { check, blank } = require('../worker/guard.js');

const head = 'module UserParser (parser) where\nimport Text.Parsec\n';

test('ordinary parsers pass', () => {
  for (const src of [
    head + 'parser = many1 digit\n',
    head + "parser = char '\\'' >> char 'x' >> foo'\nfoo' = digit\n",
    head + 'parser = string "unsafePerformIO" <|> string "foreign import"\n',
    head + '-- unsafePerformIO would be wrong here\nparser = digit\n',
    head + '{- foreign import ccall "x" -}\nparser = digit\n',
    head + '{- nested {- unsafePerformIO -} still a comment -}\nparser = digit\n',
    head + '{-# LANGUAGE ForeignFunctionInterface #-}\nparser = digit\n',
    head + 'import qualified Data.Map as M\nimport System.IO (hPutStrLn)\nparser = digit\n',
    head + 'x --> y = x\nparser = digit\n',
    head + 'parser = string "a\\\n   \\b" >> digit -- unsafePerformIO\n',
    head + 'myunsafePerformIO = 1\nunsafePerformIOx = 2\nparser = digit\n',
    head + 'import Foreignx\nparser = digit\n',
  ]) assert.deepStrictEqual(check(src), [], src);
});

test('unsafe functions are refused at their position', () => {
  assert.deepStrictEqual(check(head + 'x = unsafePerformIO getLine\n'), [{ line: 3, column: 5, message: '`unsafePerformIO` is not allowed in the playground, because it could read input the runtime needs' }]);
  for (const name of ['unsafeDupablePerformIO', 'unsafeInterleaveIO', 'unsafeIOToST', 'unsafeFixIO']) {
    assert.strictEqual(check(head + 'x = ' + name + '\n').length, 1, name);
  }
  assert.strictEqual(check(head + 'x = System.IO.Unsafe.unsafePerformIO y\n').length, 1, 'qualified use');
});

test('foreign import and unsafe modules are refused', () => {
  assert.deepStrictEqual(check(head + 'foreign import ccall "getchar" c :: IO Int\n').map((d) => [d.line, d.column]), [[3, 1]]);
  assert.deepStrictEqual(check(head + 'import System.IO.Unsafe (unsafePerformIO)\n').map((d) => [d.line, d.column, d.message.slice(0, 30)]),
    [[3, 8, 'importing `System.IO.Unsafe` i'], [3, 26, '`unsafePerformIO` is not allow']]);
  for (const m of ['GHC.IO', 'GHC.IO.Unsafe', 'Foreign', 'Foreign.Ptr', 'Foreign.Marshal.Alloc']) {
    const d = check(head + 'import qualified ' + m + ' as F\n');
    assert.deepStrictEqual(d.map((x) => [x.line, x.column]), [[3, 18]], m);
  }
});

test('blanking keeps positions and newlines', () => {
  const src = 'a "x\\"y" -- c\n{- d\n -} \'"\' b';
  const out = blank(src);
  assert.strictEqual(out.length, src.length);
  assert.deepStrictEqual(out.split('\n').length, src.split('\n').length);
  assert.match(out, /^a\s+b$/);
});

test('Arabic and emoji in strings and comments are blanked like anything else', () => {
  assert.deepStrictEqual(check(head + 'parser = string "رقم 😀" <?> "unsafePerformIO" -- 😀 unsafeInterleaveIO\n'), []);
});

test('MicroHs\'s own ways out of IO are refused', () => {
  assert.deepStrictEqual(check(head + 'import Primitives (primPerformIO)\n').map((d) => [d.line, d.column]), [[3, 8], [3, 20]]);
  assert.deepStrictEqual(check(head + 'x = _primitive "IO.performIO" y\n').map((d) => [d.line, d.column]), [[3, 5]]);
  for (const name of ['unsafeLocalState', 'accursedUnutterablePerformIO', 'Primitives.primPerformIO']) {
    assert.strictEqual(check(head + 'x = ' + name + ' y\n').length, 1, name);
  }
  for (const m of ['Mhs.Wasm.Prim', 'Mhs.Arr', 'Control.Monad.ST.Unsafe', 'Control.Monad.ST.Lazy.Unsafe', 'GHC.IO.Unsafe']) {
    assert.strictEqual(check(head + 'import ' + m + '\n').length, 1, m);
  }
  assert.strictEqual(check(head + 'import "base" Primitives\n').length, 1, 'a package import');
});

test('imports in explicit layout, after { or ;, are checked too', () => {
  assert.deepStrictEqual(check('module UserParser (parser) where { import Text.Parsec; import System.IO.Unsafe; parser = digit }\n').map((d) => [d.line, d.column]), [[1, 63]]);
  assert.deepStrictEqual(check(head + 'import Data.Char; import Primitives\n').map((d) => [d.line, d.column]), [[3, 26]]);
});

test('names that only contain the refused words pass', () => {
  for (const src of [
    head + 'foo_primitive = 1\nparser = digit\n',
    head + 'import Data.Map.Internal\nparser = digit\n',
    head + 'import Mhsx\nimport MyPrimitives\nparser = digit\n',
    head + 'primPerformIOx = 1\nparser = digit\n',
  ]) assert.deepStrictEqual(check(src), [], src);
});
