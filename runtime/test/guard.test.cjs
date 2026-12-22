// The source guard (runtime/worker/guard.js).  node --test runtime/test/
// The ${...} in these strings are Haskell's s"..." interpolations.
/* eslint-disable no-template-curly-in-string */
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const path = require('node:path');
const { check, blank, ALLOWED } = require('../worker/guard.js');

const head = 'module UserParser (parser) where\nimport Text.Parsec\n';
/** @param {string} src */
const at = (src) => check(src).map((d) => [d.line, d.column]);
/** @param {string} src */
const messages = (src) => check(src).map((d) => d.message);

test('ordinary parsers pass', () => {
  for (const src of [
    head + 'parser = many1 digit\n',
    head + "parser = char '\\'' >> char 'x' >> foo'\nfoo' = digit\n",
    head + 'parser = string "unsafePerformIO" <|> string "foreign import"\n',
    head + '-- unsafePerformIO would be wrong here\nparser = digit\n',
    head + '{- foreign import ccall "x" -}\nparser = digit\n',
    head + '{- nested {- unsafePerformIO -} still a comment -}\nparser = digit\n',
    head + '{-# LANGUAGE ForeignFunctionInterface #-}\nparser = digit\n',
    head + 'import qualified Data.Char as C\nimport Data.List (sortOn)\nparser = digit\n',
    head + 'import Data.Char qualified as C\nimport\n  Data.List\nparser = digit\n',
    head + 'import qualified Text.Parsec.Token as P\nimport Text.Parsec.Expr\nparser = digit\n',
    head + 'x --> y = x\nparser = digit\n',
    head + 'parser = string "a\\\n   \\b" >> digit -- unsafePerformIO\n',
    head + 'myunsafePerformIO = 1\nunsafePerformIOx = 2\nparser = digit\n',
    head + 'foo_primitive = 1\nprimPerformIOx = 2\nparser = digit\n',
    head + 'parser = string """\n  unsafePerformIO\n  """\n',
    head + 'parser = string "two\nlines" -- MicroHs allows a raw newline\n',
    head + 'parser = string s"${show (1 + 2 :: Int)} unsafePerformIO"\n',
    head + 'parser = (#) <$> digit <*> digit\n(#) :: Char -> Char -> Char\na # _ = a\n',
    head + 'parser = digit <* (spaces <?> "x") <* eof\n',
    head + 'parser = string "→ ∘ λ" >> return \'∀\'\n',
  ]) assert.deepStrictEqual(check(src), [], src);
});

test('every grammar the repository ships passes', () => {
  const root = path.join(__dirname, '..', '..');
  const dirs = ['spike/grammars', 'parsec-traced/golden/grammars'];
  let n = 0;
  for (const d of dirs) {
    for (const g of fs.readdirSync(path.join(root, d))) {
      const f = path.join(root, d, g, 'UserParser.hs');
      if (!fs.existsSync(f)) continue;
      assert.deepStrictEqual(check(fs.readFileSync(f, 'utf8')), [], f);
      n++;
    }
  }
  assert.ok(n >= 8, 'found the grammars (' + n + ')');
  assert.deepStrictEqual(check(fs.readFileSync(path.join(root, 'crates/parse-check/tests/corpus/Styles.hs'), 'utf8')), []);
});

test('unsafe functions are refused at their position', () => {
  assert.deepStrictEqual(check(head + 'x = unsafePerformIO getLine\n'), [{ line: 3, column: 5, message: '`unsafePerformIO` is not allowed in the playground, because it could read input the runtime needs' }]);
  for (const name of ['unsafeDupablePerformIO', 'unsafeInterleaveIO', 'unsafeIOToST', 'unsafeFixIO']) {
    assert.strictEqual(check(head + 'x = ' + name + '\n').length, 1, name);
  }
  assert.strictEqual(check(head + 'x = System.IO.Unsafe.unsafePerformIO y\n').length, 1, 'qualified use');
});

test('columns count code points, as the editor does', () => {
  assert.deepStrictEqual(at(head + 'x = "😀😀" ++ unsafePerformIO y\n'), [[3, 13]]);
  assert.deepStrictEqual(at(head + 'x =\tunsafePerformIO y\n'), [[3, 5]]);
});

test('foreign declarations and unsafe modules are refused', () => {
  assert.deepStrictEqual(at(head + 'foreign import ccall "getchar" c :: IO Int\n'), [[3, 1]]);
  assert.deepStrictEqual(at(head + 'foreign {- x -} import javascript "1" c :: IO Int\n'), [[3, 1]]);
  assert.deepStrictEqual(at(head + 'foreign export ccall c :: IO ()\n'), [[3, 1]]);
  assert.deepStrictEqual(check(head + 'import System.IO.Unsafe (unsafePerformIO)\n').map((d) => [d.line, d.column, d.message.slice(0, 30)]),
    [[3, 8, 'importing `System.IO.Unsafe` i'], [3, 26, '`unsafePerformIO` is not allow']]);
  for (const m of ['GHC.IO', 'GHC.IO.Unsafe', 'Foreign', 'Foreign.Ptr', 'Foreign.Marshal.Alloc']) {
    assert.deepStrictEqual(at(head + 'import qualified ' + m + ' as F\n'), [[3, 18]], m);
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
  assert.deepStrictEqual(at(head + 'import Primitives (primPerformIO)\n'), [[3, 8], [3, 20]]);
  assert.deepStrictEqual(at(head + 'x = _primitive "IO.performIO" y\n'), [[3, 5]]);
  for (const name of ['unsafeLocalState', 'accursedUnutterablePerformIO', 'Primitives.primPerformIO']) {
    assert.strictEqual(check(head + 'x = ' + name + ' y\n').length, 1, name);
  }
  for (const m of ['Mhs.Wasm.Prim', 'Mhs.Arr', 'Control.Monad.ST.Unsafe', 'Control.Monad.ST.Lazy.Unsafe', 'GHC.IO.Unsafe']) {
    assert.strictEqual(check(head + 'import ' + m + '\n').length, 1, m);
  }
  assert.strictEqual(check(head + 'import "base" Primitives\n').length, 1, 'a package import');
});

test('imports in explicit layout, after { or ;, are checked too', () => {
  assert.deepStrictEqual(at('module UserParser (parser) where { import Text.Parsec; import System.IO.Unsafe; parser = digit }\n'), [[1, 63]]);
  assert.deepStrictEqual(at(head + 'import Data.Char; import Primitives\n'), [[3, 26]]);
});

test('imports are allowed from a list, not refused from one', () => {
  for (const m of ['Data.Map', 'Data.Map.Internal', 'Mhsx', 'MyPrimitives', 'Foreignx', 'System.IO', 'Debug.Trace',
    'Data.Coerce', 'Unsafe.Coerce', 'Control.Exception', 'Data.Typeable', 'Control.Monad.ST_Type', 'Data.IORef',
    'Text.Parsec.Trace', 'Text.Parsec.Trace.Run', 'Text.Parsec.Prim.Internal', 'Harness\'', 'UserParser', 'Foo#']) {
    assert.deepStrictEqual(at(head + 'import ' + m + '\n'), [[3, 8]], m);
    assert.match(messages(head + 'import ' + m + '\n')[0], /^importing `[^`]+` isn't on the playground's list of importable modules/, m);
  }
  // The reason is the list, not what the module does: most of what isn't on
  // it is pure, only not checked yet.
  assert.deepStrictEqual(messages(head + 'import Data.Map\n'), ['importing `Data.Map` isn\'t on the playground\'s list of importable modules: '
    + 'the Prelude, Parsec\'s public modules and some pure modules of base (the list is `ALLOWED` in runtime/worker/guard.js)']);
  for (const m of ['Prelude', 'Text.Parsec', 'Text.Parsec.Expr', 'Text.ParserCombinators.Parsec.Char', 'Data.Char',
    'Data.List', 'Data.Functor.Identity', 'Control.Monad', 'Numeric', 'Text.Printf']) {
    assert.ok(ALLOWED.has(m), m);
    assert.deepStrictEqual(check(head + 'import ' + m + '\n'), [], m);
  }
  assert.deepStrictEqual(at(head + 'import {-# SOURCE #-} System.IO\n'), [[3, 23]]);
});

// Ways round the old guard, from issues #31-#35 and from reading MicroHs's
// lexer. Each one read the runtime's nonce file on the real build.
test('#32: the ST constructor from Control.Monad.ST_Type is refused', () => {
  const src = head + 'import Control.Monad.ST (runST)\nimport Control.Monad.ST_Type (ST(..))\nparser = return (runST (ST (readFile "ex/nonce")))\n';
  assert.deepStrictEqual(at(src), [[3, 8], [4, 8]]);
});

test('#33: a Unicode operator ending in -- does not start a comment', () => {
  assert.deepStrictEqual(at('module UserParser (parser) where { import Text.Parsec hiding ((∘--)) ; import System.IO.Unsafe ; x = 1 }\n'), [[1, 79]]);
  assert.deepStrictEqual(at(head + 'x = 1 ∘-- unsafePerformIO\n'), [[3, 11]]);
  assert.deepStrictEqual(at(head + 'x = 1 \uD800-- unsafePerformIO\n'), [[3, 11]], 'a lone surrogate is U+FFFD, a symbol');
});

test('#31/#33/#35: LANGUAGE CPP is refused, as MicroHs finds it', () => {
  for (const p of ['{-# LANGUAGE CPP #-}', '{-# language cpp #-}', '{-# LANGUAGE Haskell2010,CPP #-}', '{- {-# LANGUAGE CPP #-} -}', '{-# LANGUAGE NoImplicitPrelude, CPP #-}']) {
    const d = check(p + '\n#define M System.IO.Unsafe\n' + head);
    assert.deepStrictEqual(d.map((x) => [x.line, x.column]), [[1, p.indexOf('{-#') + 1]], p);
    assert.match(d[0].message, /CPP/, p);
  }
  // MicroHs only looks before `module`, and skips -- comments.
  assert.deepStrictEqual(check(head + '{-# LANGUAGE CPP #-}\nparser = digit\n'), []);
  assert.deepStrictEqual(check('-- {-# LANGUAGE CPP #-}\n' + head + 'parser = digit\n'), []);
});

test('a triple-quoted string does not hide the rest of the line', () => {
  assert.deepStrictEqual(at('module UserParser (parser) where { import Text.Parsec ; x = """a""" ; import System.IO.Unsafe }\n'), [[1, 78]]);
});

test('a string with a raw newline does not hide the next line', () => {
  assert.deepStrictEqual(at(head + 'x = "a\n"; y = _primitive "IO.performIO" (readFile "ex/nonce")\n'), [[4, 8]]);
});

test('code in an interpolated string is checked', () => {
  assert.deepStrictEqual(at(head + 'parser = return s"${_primitive "IO.performIO" (readFile "ex/nonce") :: String}"\n'), [[3, 21]]);
  assert.deepStrictEqual(at(head + 'parser = return s"""\n  ${ {- } -} unsafePerformIO "}" }\n  """\n'), [[4, 14]]);
  // MicroHs drops the rest of an interpolation after a lexical error.
  assert.match(blank(head + 'x = s"${ 1 \f unsafePerformIO }"\n').split('\n')[2], /^x = +1 +$/);
});

test('many `${` left open take linear time, not quadratic', () => {
  // Each is looked ahead from to the end of the module; this took 55 s and 7 s.
  for (const src of [
    head + 'x = s"' + '${'.repeat(20000) + '"\n',
    head + Array.from({ length: 4000 }, (_, i) => 'x' + i + ' = s"${').join('\n') + '\n',
  ]) {
    const t0 = performance.now();
    const d = check(src);
    const ms = performance.now() - t0;
    assert.ok(ms < 2000, src.length + ' characters took ' + Math.round(ms) + ' ms');
    assert.deepStrictEqual(d.map((x) => x.message), ['there are too many `${` here for the playground to check the module']);
  }
  // A few are fine: MicroHs takes them as part of the string.
  assert.deepStrictEqual(check(head + 'parser = string s"$${ a" <|> string s"${ b"\n'), []);
});

test('an import after `where` on the same line is checked', () => {
  assert.deepStrictEqual(at('module UserParser (parser) where import System.IO.Unsafe\n'), [[1, 41]]);
});

test('#! and #line skip a line only where MicroHs does', () => {
  // On line 1, `#!` is a shebang: MicroHs skips the line, so `{-` there opens nothing.
  assert.deepStrictEqual(at('#! {-\n' + head + 'import System.IO.Unsafe\n-}\n'), [[4, 8]]);
  // `#line` at column 1 is skipped too, and sets the line number.
  assert.deepStrictEqual(at(head + '#line 1 {-\nimport System.IO.Unsafe\n-}\n'), [[4, 8]]);
  assert.deepStrictEqual(at('{-# LINE 1 #-}\n#! {-\n' + head + 'import System.IO.Unsafe\n-}\n'), [[5, 8]], 'LINE pragma');
  // Elsewhere `#!` is an operator, and a comment after it is a comment.
  assert.deepStrictEqual(check(head + 'x = 1\n#! {-\nimport System.IO.Unsafe\n-}\n'), []);
});

test('(# follows MicroHs: a comment after it when #) closes it', () => {
  assert.deepStrictEqual(check(head + 'x = (#-- unsafePerformIO\n  1 #)\n'), []);
  assert.deepStrictEqual(at(head + 'x = (#-- unsafePerformIO)\n'), [[3, 10]]);
  assert.deepStrictEqual(at('(#'.repeat(20000)).length, 1, 'too many (# to check');
});

test('many `(#` with nothing nested are refused as too many, not as nested', () => {
  // Each `(#` looks ahead past the next one, so the look-aheads chain.
  assert.deepStrictEqual(check('x = ' + '(# a ) '.repeat(5000)),
    [{ line: 1, column: 5, message: 'there are too many `(#` here for the playground to check the module' }]);
});

test('characters this browser does not know are refused in code', () => {
  const d = check(head + 'x = 1 \u0378 2\n');
  assert.deepStrictEqual(d.map((x) => [x.line, x.column]), [[3, 7]]);
  assert.match(d[0].message, /U\+0378/);
  assert.deepStrictEqual(check(head + 'x = "\u0378" -- \u0378\n'), []);
});

test('CRLF line ends', () => {
  assert.deepStrictEqual(check((head + 'parser = many1 digit -- x\n').replace(/\n/g, '\r\n')), []);
  assert.deepStrictEqual(at((head + 'x = unsafePerformIO\n').replace(/\n/g, '\r\n')), [[3, 5]]);
});

// Review 2 of #37: the check used to stop at a lexical error and pass the
// module, so anything after it went unchecked.
const unreadable = (why) => 'MicroHs cannot read the module from here (' + why + '), so the playground cannot check it';
const explicit = 'module UserParser (parser) where { ';
const nonce = ' ; import Control.Monad.ST_Type (ST(..)) ; import Control.Monad.ST (runST) ; parser = return (runST (ST (readFile "ex/nonce"))) }\n';

test('a bad escape in a character literal is refused there', () => {
  assert.deepStrictEqual(check(explicit + "x = '\\q'" + nonce), [{ line: 1, column: 40, message: unreadable('Bad \\ escape') }]);
  assert.deepStrictEqual(at(explicit + 'x = s"${ \'\\q\' }"' + nonce), [[1, 45]], 'in an interpolation');
});

test('a character literal of two characters is refused there', () => {
  assert.deepStrictEqual(check(explicit + "x = 'ab'" + nonce), [{ line: 1, column: 40, message: unreadable('Illegal Char literal') }]);
});

test('a string left open is refused where it starts', () => {
  // It runs to the end, so what follows it is never code.
  assert.deepStrictEqual(check(head + 'x = "abc\nimport System.IO.Unsafe\ny = unsafePerformIO z\n'),
    [{ line: 3, column: 5, message: unreadable('unterminated Char/String literal') }]);
});

test('other lexical errors are refused there', () => {
  assert.deepStrictEqual(check(explicit + 'x = "a\\  q"' + nonce), [{ line: 1, column: 45, message: unreadable('bad string gap') }]);
  assert.deepStrictEqual(at(head + 'parser = digit\n{- unsafePerformIO\n'), [[4, 1]], 'a comment left open');
  assert.deepStrictEqual(at(explicit + 'x = 1 \u0001' + nonce), [[1, 42]], 'a control character');
});
