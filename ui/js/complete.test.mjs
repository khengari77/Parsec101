// What the grammar editor suggests where the caret is (complete.js):
// names in scope from the grammar itself, its imports and the Prelude,
// ranked, and nothing in comments, strings and character literals.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { suggest, matchName, detailOf, KEYWORDS, positionInfo } from './complete.js';

/** suggest() at the `‸` in `src`. */
const at = (src, opts) => {
  const pos = src.indexOf('‸');
  assert.ok(pos >= 0, 'the source marks the caret with ‸');
  return { ...suggest(src.slice(0, pos) + src.slice(pos + 1), pos, opts), pos };
};
const names = (r) => (r.options || []).map((o) => o.name);
const find = (r, name, module) => (r.options || []).find((o) => o.name === name && (module === undefined || o.module === module));

const PARSEC = 'import Text.Parsec\nimport Text.Parsec.String (Parser)\n\n';

test('two letters of a Parsec name offer it first, with its type and doc', () => {
  const r = at(`${PARSEC}digits = man‸`);
  assert.equal(r.from, r.pos - 3);
  assert.equal(r.options[0].name, 'many');
  assert.equal(r.options[0].sig, 'ParsecT s u m a -> ParsecT s u m [a]');
  assert.match(r.options[0].doc, /^many p applies the parser p zero or more times\.$/);
  assert.equal(r.options[0].module, 'Text.Parsec');
  for (const n of ['many1', 'manyTill']) assert.ok(names(r).includes(n), n);
  // Prelude is in scope too, after Parsec.
  assert.ok(names(r).indexOf('many1') < names(r).indexOf('mapM') || !names(r).includes('mapM'));
});

test('one letter offers nothing until asked; Ctrl-Space (explicit) offers', () => {
  assert.equal(at(`${PARSEC}x = m‸`).reason, 'short');
  const r = at(`${PARSEC}x = m‸`, { explicit: true });
  assert.ok(names(r).includes('many'));
  const all = at(`${PARSEC}x = ‸`, { explicit: true });
  assert.ok(all.options.length > 50, 'everything in scope, cut to a page');
  assert.equal(all.from, all.pos);
});

test("the grammar's own top-level names come first, with their signatures", () => {
  const src = `${PARSEC}-- | A whole number. Digits only.\nnumber :: Parser Int\nnumber = read <$> many1 digit\n\nnumbers = sepBy num‸ (char ',')\n`;
  const r = at(src);
  assert.equal(r.options[0].name, 'number');
  assert.equal(r.options[0].sig, 'Parser Int');
  assert.equal(r.options[0].doc, 'A whole number.');
  assert.equal(r.options[0].module, null);
  assert.equal(r.options[0].tier, 0);
});

test('ranking: the prefix first, then by where the name comes from, keywords last', () => {
  const src = `${PARSEC}spacey = undefined\nx = sp‸`;
  const r = at(src);
  assert.equal(r.options[0].name, 'spacey');
  const tiers = r.options.filter((o) => o.match.cls === 0).map((o) => o.tier);
  assert.deepEqual(tiers, [...tiers].sort((a, b) => a - b), 'tiers never go down among prefix matches');
  assert.ok(names(r).indexOf('spaces') < names(r).indexOf('span'), 'Parsec before the Prelude');
  const w = at(`${PARSEC}x = 1\n  whe‸`);
  assert.deepEqual(names(w), ['where']);
  assert.equal(w.options[0].kind, 'keyword');
  // A case-sensitive prefix beats a case-insensitive one, which beats a word inside the name.
  const by = at(`${PARSEC}x = by‸`);
  const i = (n) => names(by).indexOf(n);
  assert.ok(i('sepBy') > 0, 'sepBy is found by a word inside it');
  assert.ok(by.options.every((o, k) => k === 0 || by.options[k - 1].match.cls <= o.match.cls));
});

test('qualified imports: P. offers what P names, and the bare names are not in scope', () => {
  const src = 'import qualified Text.Parsec as P\n\nx = P.‸';
  const r = at(src);
  assert.equal(r.from, r.pos);
  assert.ok(names(r).includes('many'));
  assert.ok(names(r).includes('sepBy'));
  assert.ok(!names(r).includes('map'), "P is Parsec's, not the Prelude's");
  const m = at('import qualified Text.Parsec as P\n\nx = P.ma‸');
  assert.equal(m.options[0].name, 'many');
  assert.equal(m.from, m.pos - 2);
  const bare = at('import qualified Text.Parsec as P\n\nx = man‸');
  assert.equal(find(bare, 'many', 'Text.Parsec'), undefined);
  // Without `as`, the module's own name qualifies.
  const full = at('import qualified Text.Parsec\n\nx = Text.Parsec.ma‸');
  assert.equal(full.options[0].name, 'many');
  assert.equal(at('import Text.Parsec\n\nx = Q.ma‸').reason, 'qualifier');
});

test('import lists and hiding', () => {
  const only = at('import Text.Parsec (many, (<|>))\n\nx = man‸');
  assert.ok(names(only).includes('many'));
  assert.ok(!names(only).includes('manyTill'));
  const hid = at('import Text.Parsec hiding (many)\n\nx = man‸');
  assert.ok(!names(hid).includes('many'));
  assert.ok(names(hid).includes('many1'));
  // A type with (..) brings its constructors.
  const ty = at('import Data.Maybe (Maybe(..))\nimport Prelude ()\n\nx = Ju‸');
  assert.deepEqual(names(ty), ['Just']);
  assert.equal(ty.options[0].kind, 'c');
});

test('the Prelude: implicit, unless NoImplicitPrelude or an explicit import says otherwise', () => {
  assert.ok(names(at('x = ma‸')).includes('map'));
  assert.ok(!names(at('{-# LANGUAGE NoImplicitPrelude #-}\nx = ma‸')).includes('map'));
  assert.ok(!names(at('import Prelude hiding (map)\nx = ma‸')).includes('map'));
  assert.ok(names(at('import Prelude hiding (map)\nx = ma‸')).includes('mapM'));
  const io = find(at('main = putS‸'), 'putStrLn');
  assert.equal(io.sig, 'String -> IO ()');
  assert.equal(io.tier, 2);
});

test('nothing in comments, strings, character literals or pragmas', () => {
  assert.equal(at(`${PARSEC}-- man‸`).reason, 'comment');
  assert.equal(at(`${PARSEC}x = 1 -- man‸`).reason, 'comment');
  assert.equal(at(`${PARSEC}{- man‸`).reason, 'comment');
  assert.equal(at(`${PARSEC}{- a {- b -} man‸`).reason, 'comment');
  assert.equal(at(`${PARSEC}x = "man‸`).reason, 'string');
  assert.equal(at(`${PARSEC}x = "a\\" man‸`).reason, 'string');
  assert.equal(at(`${PARSEC}x = 'm‸'`, { explicit: true }).reason, 'char');
  assert.equal(at('{-# LANGUAGE Overlo‸ #-}').reason, 'comment');
  // Just after a closed comment or string is code again.
  assert.equal(at(`${PARSEC}x = {- a -} man‸`).options[0].name, 'many');
  assert.equal(at(`${PARSEC}x = "a" <|> man‸`).options[0].name, 'many');
  // ---> is an operator, not a comment.
  assert.equal(at(`${PARSEC}x = a ---> man‸`).options[0].name, 'many');
});

test('import lines: module names, the words qualified, as and hiding, and the names a list can take', () => {
  const mod = at('import Text.Pa‸');
  assert.equal(mod.from, mod.pos - 'Text.Pa'.length);
  assert.equal(mod.options[0].name, 'Text.Parsec');
  assert.equal(mod.options[0].kind, 'module');
  assert.ok(names(at('import Char‸')).includes('Data.Char'), 'a module by its last part');
  assert.ok(names(at('import qu‸')).includes('qualified'));
  assert.ok(names(at('import qualified Data.Ch‸')).includes('Data.Char'));
  assert.deepEqual(names(at('import Text.Parsec hi‸')), ['hiding']);
  assert.equal(at('import qualified Text.Parsec as Pa‸').reason, 'import');
  const list = at('import Text.Parsec (ma‸');
  assert.equal(list.options[0].name, 'many');
  assert.ok(names(at('import Text.Parsec (many, sat‸')).includes('satisfy'));
  assert.ok(names(at('import Text.Parsec\n  ( many\n  , sepB‸\n  )\n')).includes('sepBy'));
  assert.ok(names(at('import Text.Parsec hiding (ma‸)')).includes('many'));
  // The code after an import is code again.
  assert.equal(at('import Text.Parsec (many)\nx = man‸').options[0].name, 'many');
});

test('an import still being typed already counts', () => {
  const r = at('import Text.Parsec\nimport qualified Data.Char as C\nx = C.isD‸');
  assert.equal(r.options[0].name, 'isDigit');
});

test('matchName: prefix, any-case prefix, a word inside the name', () => {
  assert.deepEqual(matchName('many', 'man'), { cls: 0, ranges: [0, 3] });
  assert.deepEqual(matchName('Many', 'man'), { cls: 1, ranges: [0, 3] });
  assert.deepEqual(matchName('sepBy', 'by'), { cls: 2, ranges: [3, 5] });
  assert.deepEqual(matchName('skip_many', 'many'), { cls: 2, ranges: [5, 9] });
  assert.deepEqual(matchName('Data.Char', 'Char'), { cls: 2, ranges: [5, 9] });
  assert.equal(matchName('remany', 'many'), null, 'not in the middle of a word');
  assert.deepEqual(matchName('x', ''), { cls: 0, ranges: [] });
});

test('detailOf: a signature cut to fit the list, a type or class head as it is', () => {
  assert.equal(detailOf({ kind: 'v', sig: 'ParsecT s u m a -> ParsecT s u m [a]' }), 'ParsecT s u m a -> ParsecT s u m [a]');
  const long = detailOf({ kind: 'v', sig: 'Stream s m Char => ParsecT s u m a -> ParsecT s u m end -> ParsecT s u m [a]' });
  assert.ok(long.length <= 40 && long.endsWith('…'), long);
  assert.equal(detailOf({ kind: 't', sig: 'data Maybe a' }), 'data Maybe a');
  assert.equal(detailOf({ kind: 'v', sig: null }), null);
  assert.equal(detailOf({ kind: 'keyword', sig: null }), 'keyword');
  assert.ok(KEYWORDS.includes('where') && KEYWORDS.includes('let'));
});

test('a name being defined is not offered back as itself only', () => {
  // `pars` alone on a line is not yet a definition: what is in scope that starts so.
  const r = at(`${PARSEC}pars‸`);
  assert.ok(names(r).includes('parse'));
  assert.ok(!names(r).includes('pars'));
});

test("the panel: beside the list when it fits, else right below or above it, as wide as the list", () => {
  const rect = (left, top, right, bottom) => ({ left, top, right, bottom });
  const view = { textDirection: 0 };
  const tooltip = { offsetWidth: 373, offsetHeight: 108, clientLeft: 1 };
  // A desktop: room on the right.
  const wide = positionInfo(view, rect(87, 316, 460, 424), rect(87, 317, 460, 335), rect(0, 0, 300, 80), rect(0, 0, 1440, 1000), tooltip);
  assert.equal(wide.class, 'cm-completionInfo-right');
  assert.match(wide.style, /^top: 1(\.\d+)?px; max-width: /);
  // A 390 px phone: no room beside, more below.
  const list = rect(17.5, 366.5, 390, 474);
  const below = positionInfo(view, list, rect(17.5, 367, 390, 385), rect(0, 0, 343, 95), rect(0, 0, 390, 844), tooltip);
  assert.equal(below.class, 'cm-completionInfo-below');
  assert.match(below.style, /^top: 100%; left: -1px; width: 373px; max-width: none; max-height: \d+(\.\d+)?px; overflow-y: auto$/);
  // The list low on the phone's screen: above it.
  const low = rect(17.5, 700, 390, 808);
  const above = positionInfo(view, low, rect(17.5, 701, 390, 719), rect(0, 0, 343, 95), rect(0, 0, 390, 844), tooltip);
  assert.equal(above.class, 'cm-completionInfo-above');
  assert.match(above.style, /^bottom: 100%; /);
});
