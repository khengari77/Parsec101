// node --test ui/js/hs-scan.test.mjs
// The scanner the editor's suggestions read a grammar with (hs-scan.js).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { tokenize, contextAt, readHeader, localDefs, firstSentence } from './hs-scan.js';

/** The context at the `|` in `src`, with the `|` taken out. */
function ctx(src) {
  const pos = src.indexOf('|');
  const text = src.slice(0, pos) + src.slice(pos + 1);
  return contextAt(tokenize(text), pos);
}

test('code, comments, strings and character literals', () => {
  assert.equal(ctx('foo = ma|'), 'code');
  assert.equal(ctx('foo = 1 -- ma|'), 'comment');
  assert.equal(ctx('-- | doc ma|\nfoo = 1'), 'comment');
  assert.equal(ctx('foo = 1 {- ma| -} + 2'), 'comment');
  assert.equal(ctx('foo = 1 {- a {- nested -} ma| -} + 2'), 'comment');
  assert.equal(ctx('foo = 1 {- open ma|'), 'comment');
  assert.equal(ctx('{-# LANGUAGE Fo| #-}'), 'comment');
  assert.equal(ctx('foo = "ma|"'), 'string');
  assert.equal(ctx('foo = "open ma|'), 'string');
  assert.equal(ctx('foo = "esc \\" ma|"'), 'string');
  assert.equal(ctx('foo = "s"|'), 'code');
  assert.equal(ctx('foo = "s" ++ ma|'), 'code');
  assert.equal(ctx("foo = 'a'|"), 'code');
  assert.equal(ctx("foo = '|"), 'char');
  assert.equal(ctx("foo = '\\n' : ma|"), 'code');
  // A comment opener inside a string is not one.
  assert.equal(ctx('foo = "{-" ++ ma|'), 'code');
  assert.equal(ctx('foo = "--" ++ ma|'), 'code');
  // `-->` is an operator, not a comment; `x'` is a name, not a literal.
  assert.equal(ctx('foo = a --> ma|'), 'code');
  assert.equal(ctx("foo x' = x' + ma|"), 'code');
  // After a line comment, the next line is code again.
  assert.equal(ctx('-- c\nfoo = ma|'), 'code');
});

test('qualified names are one token', () => {
  const t = tokenize('P.many Data.Map.insert P.<|> Just x.y');
  assert.deepEqual(t.map((x) => [x.k, x.qual ?? null, x.name ?? x.s]), [
    ['id', 'P', 'many'],
    ['id', 'Data.Map', 'insert'],
    ['id', 'P', '<|>'],
    ['id', '', 'Just'],
    ['id', '', 'x'],
    ['sym', null, '.'],
    ['id', '', 'y'],
  ]);
});

test('imports: lists, hiding, qualified and as', () => {
  const src = [
    '{-# LANGUAGE NoImplicitPrelude #-}',
    'module Main (main) where',
    'import Text.Parsec (many, (<|>), ParseError, Parsec(..), Stream(uncons))',
    'import qualified Text.Parsec as P',
    'import Text.Parsec.Char qualified as C',
    'import Data.List hiding (insert)',
    'import Prelude',
    '  (map,',
    '   filter)',
    'main = 1',
  ].join('\n');
  const h = readHeader(tokenize(src));
  assert.equal(h.module, 'Main');
  assert.equal(h.noImplicitPrelude, true);
  const brief = h.imports.map(({ module, qualified, as, hiding, items }) => ({ module, qualified, as, hiding, items }));
  assert.deepEqual(brief, [
    {
      module: 'Text.Parsec', qualified: false, as: null, hiding: false,
      items: [
        { name: 'many', upper: false },
        { name: '<|>', upper: false },
        { name: 'ParseError', upper: true },
        { name: 'Parsec', upper: true, subs: true },
        { name: 'Stream', upper: true, subs: ['uncons'] },
      ],
    },
    { module: 'Text.Parsec', qualified: true, as: 'P', hiding: false, items: null },
    { module: 'Text.Parsec.Char', qualified: true, as: 'C', hiding: false, items: null },
    { module: 'Data.List', qualified: false, as: null, hiding: true, items: [{ name: 'insert', upper: false }] },
    { module: 'Prelude', qualified: false, as: null, hiding: false, items: [{ name: 'map', upper: false }, { name: 'filter', upper: false }] },
  ]);
  // The import whose list a caret is in: its list starts after `(`.
  const first = h.imports[0];
  assert.equal(src.slice(first.listFrom - 1, first.listFrom), '(');
  assert.equal(first.listClosed, true);
});

test('an import being typed', () => {
  const h = readHeader(tokenize('import Text.Parsec (ma\nfoo = 1'));
  assert.equal(h.imports.length, 1);
  assert.equal(h.imports[0].listClosed, false);
  assert.deepEqual(h.imports[0].items, [{ name: 'ma', upper: false }]);
  assert.equal(readHeader(tokenize('x = 1')).noImplicitPrelude, false);
});

test('top-level definitions, with their signatures', () => {
  const src = [
    'module Main where',
    'import Text.Parsec',
    '',
    '-- | A number.',
    'number :: Parsec String ()',
    '         Int',
    'number = read <$> many1 digit',
    '',
    'expr, term :: Parser Int',
    'expr = term',
    'term = number',
    '',
    'helper x',
    '  | x > 0 = x',
    '  | otherwise = 0',
    "go' = 1",
    'a `orElse` b = a <|> b',
    'x <+> y = x',
    'data Op = Plus | Minus Int deriving Show',
    'data Cfg = Cfg { width, height :: Int, name :: String }',
    'newtype Wrap a = Wrap { unWrap :: a }',
    'type Parser = Parsec String ()',
    'class Pretty a where',
    '  pretty :: a -> String',
    '  prettyList :: [a] -> String',
    'instance Pretty Op where',
    '  pretty _ = "op"',
    'main :: IO ()',
    'main = do',
    '  let inner = 1',
    '  print (parse number "" "1")',
  ].join('\n');
  const defs = localDefs(src);
  const show = defs.map((d) => `${d.kind} ${d.name}${d.sig ? ` :: ${d.sig}` : ''}${d.parent ? ` (${d.parent})` : ''}`);
  assert.deepEqual(show, [
    'value number :: Parsec String () Int',
    'value expr :: Parser Int',
    'value term :: Parser Int',
    'value helper',
    "value go'",
    'value orElse',
    'type Op :: data Op',
    'constructor Plus :: Op (Op)',
    'constructor Minus :: Int -> Op (Op)',
    'type Cfg :: data Cfg',
    'value width :: Cfg -> Int (Cfg)',
    'value height :: Cfg -> Int (Cfg)',
    'value name :: Cfg -> String (Cfg)',
    'constructor Cfg :: Int -> Int -> String -> Cfg (Cfg)',
    'type Wrap :: newtype Wrap a',
    'value unWrap :: Wrap a -> a (Wrap)',
    'constructor Wrap :: a -> Wrap a (Wrap)',
    'type Parser :: type Parser = Parsec String ()',
    'class Pretty :: class Pretty a',
    'value pretty :: Pretty a => a -> String (Pretty)',
    'value prettyList :: Pretty a => [a] -> String (Pretty)',
    'value main :: IO ()',
  ]);
  assert.equal(defs[0].doc, 'A number.');
});

test('signatures as a library writes them', () => {
  const src = [
    'module M (x) where',
    'import qualified Prelude()',
    '-- | @many p@ applies the parser @p@ /zero/ or more times. Returns a',
    '--    list of the returned values of @p@.',
    '--',
    '-- >  identifier  = many letter',
    '',
    'many :: forall s u m a . ParsecT s u m a -> ParsecT s u m [a]',
    'many = undefined',
    'class (Monad m) => Stream s m t | s -> t where',
    '  -- | Takes one token off.',
    '  uncons :: s -> m (Maybe (t, s))',
    'class Functor f where',
    '  fmap :: forall a b . (a -> b) -> f a -> f b',
    '  liftF :: (Show a, Eq a) => a -> f a',
    'data Complex a = !a :+ !a',
    'data P = P !Int {-# UNPACK #-} !(Maybe [Int])',
    'data R = R',
    '  { f1 :: Int',
    '    -- ^ The first.',
    '  , -- | The second.',
    '    f2 :: !Bool',
    '  } deriving (Eq)',
    'pattern Empty :: Text',
    'pattern Empty <- (null -> True)',
    'import qualified Prelude(); import MiniPrelude',
    '#if defined(__MHS__)',
    'mhs :: Int',
    '#endif',
  ].join('\n');
  const defs = localDefs(src, { cpp: true });
  const by = (n) => defs.find((d) => d.name === n);
  assert.equal(by('many').sig, 'ParsecT s u m a -> ParsecT s u m [a]');
  assert.equal(firstSentence(by('many').doc), 'many p applies the parser p zero or more times.');
  assert.equal(by('Stream').sig, 'class (Monad m) => Stream s m t');
  assert.equal(by('uncons').sig, 'Stream s m t => s -> m (Maybe (t, s))');
  assert.equal(by('uncons').doc, 'Takes one token off.');
  assert.equal(by('fmap').sig, 'Functor f => (a -> b) -> f a -> f b');
  assert.equal(by('liftF').sig, '(Functor f, Show a, Eq a) => a -> f a');
  assert.equal(by('Complex').sig, 'data Complex a');
  assert.equal(by('P').kind, 'type');
  assert.equal(defs.find((d) => d.name === 'P' && d.kind === 'constructor').sig, 'Int -> (Maybe [Int]) -> P');
  assert.equal(by('f1').doc, 'The first.');
  assert.equal(by('f2').doc, 'The second.');
  assert.equal(by('f2').sig, 'R -> Bool');
  assert.ok(by('mhs'));
  assert.deepEqual(defs.filter((d) => d.name === 'Empty'), [{ name: 'Empty', kind: 'constructor', sig: 'Text' }]);
  assert.deepEqual(readHeader(tokenize(src, { cpp: true })).imports.map((i) => i.module), ['Prelude', 'Prelude', 'MiniPrelude']);
  assert.deepEqual(readHeader(tokenize('module M (default Num, x) where')).exports, [{ name: 'x', upper: false }]);
});

test('the first sentence of a doc', () => {
  assert.equal(firstSentence(String.raw`Parses a newline character (\'\\n\'). Returns it.`), String.raw`Parses a newline character ('\n').`);
  assert.equal(firstSentence("A synonym for '<?>', but as a function. More."), 'A synonym for <?>, but as a function.');
  assert.equal(firstSentence('Like "Text.Parsec.Char", e.g. a thing. Then.'), 'Like Text.Parsec.Char, e.g. a thing.');
  assert.equal(firstSentence('No full stop'), 'No full stop');
  assert.equal(firstSentence('one\n\ntwo'), 'one');
  assert.equal(firstSentence(''), '');
  assert.equal(firstSentence(null), '');
  const long = firstSentence('word '.repeat(100));
  assert.ok(long.length <= 200 && long.endsWith('\u2026'), long);
});

test('a module with no header, and odd lines', () => {
  const src = 'foo = 1\n  where bar = 2\n"stray\nbaz :: Int\nbaz = 3\n';
  assert.deepEqual(localDefs(src).map((d) => d.name), ['foo', 'baz']);
  // Text that is no Haskell at all gives nothing, and doesn't throw.
  assert.deepEqual(localDefs('))) (( :: = |'), []);
  assert.deepEqual(localDefs(''), []);
});
