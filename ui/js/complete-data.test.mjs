// node --test ui/js/complete-data.test.mjs
// ui/js/complete-data.js against the script that writes it
// (ui/scripts/complete-data.mjs). With MICROHS_CLONE set to a MicroHs clone
// that has the pinned commit, the whole file is made again and compared;
// without it, the Parsec half is (ci/check-complete-data.sh does the whole
// file in CI's App job).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import process from 'node:process';
import data from './complete-data.js';
import { resolve, tables, render, generate, pinnedCommit, allowedModules, isParsec, readParsec, OUT } from '../scripts/complete-data.mjs';

test('the tables are for the pinned MicroHs', () => {
  assert.equal(data.microhs, pinnedCommit(), 'spike/toolchain.env moved MICROHS_COMMIT: run ui/scripts/complete-data.mjs');
});

test('every importable module has its exports, and the Prelude and Parsec have the usual ones', () => {
  assert.deepEqual(Object.keys(data.exports), allowedModules());
  const names = (m) => new Set(data.exports[m].map((i) => data.entities[i][0]));
  for (const n of ['map', 'foldr', 'Just', 'Maybe', 'show', 'putStrLn', 'fmap']) assert.ok(names('Prelude').has(n), n);
  assert.ok(!names('Prelude').has('many'));
  for (const n of ['many', 'many1', 'char', 'string', 'try', 'parse', 'ParseError', 'sepBy', 'between', 'eof', 'letter', 'digit']) assert.ok(names('Text.Parsec').has(n), n);
  assert.ok(names('Text.Parsec.Token').has('makeTokenParser'));
  const many = data.entities.find((e) => e[0] === 'many' && data.modules[e[5]] === 'Text.Parsec.Prim');
  assert.equal(many[2], 'ParsecT s u m a -> ParsecT s u m [a]');
  assert.equal(many[3], 'many p applies the parser p zero or more times.');
});

test('the Parsec half matches parsec-traced/src', () => {
  // Without MicroHs's lib/, base names are missing: compare what Parsec defines.
  const parsec = allowedModules().filter(isParsec);
  const { exports } = resolve(parsec, readParsec);
  const fresh = tables(exports, data.microhs);
  const own = (d, m) => d.exports[m]
    .map((i) => d.entities[i])
    .filter((e) => isParsec(d.modules[e[5]]))
    .map((e) => JSON.stringify([...e.slice(0, 5), d.modules[e[5]]]))
    .sort();
  for (const m of parsec) assert.deepEqual(own(data, m), own(fresh, m), `${m}: run ui/scripts/complete-data.mjs`);
});

test('the whole file matches its sources', (t) => {
  const clone = process.env.MICROHS_CLONE;
  if (!clone) { t.skip('MICROHS_CLONE is not set (ci/check-complete-data.sh checks this in CI)'); return; }
  assert.equal(generate(clone).text, fs.readFileSync(OUT, 'utf8'), 'out of date: run node ui/scripts/complete-data.mjs --microhs CLONE');
});

test('exports through import lists, hiding, re-exports and cycles', () => {
  const src = {
    Prelude: 'module Prelude (module Base, Maybe(..)) where\nimport Base (map, Bool(..))\ndata Maybe a = Nothing | Just a',
    Base: 'module Base where\nimport qualified Prelude()\nimport Cyc\ndata Bool = False | True\nmap :: (a -> b) -> [a] -> [b]\nmap = undefined\nfilter = undefined',
    Cyc: 'module Cyc (cyc, map) where\nimport qualified Prelude()\nimport Base\ncyc = 1',
    Lib: 'module Lib (one, T(..), C(m1), module Lib, Base.filter, two) where\nimport qualified Base\nimport Prelude hiding (Just)\nimport Other as O\none = 1\ndata T = A | B { fld :: Int }\nclass C a where\n  m1 :: a\n  m2 :: a\n_hidden = 2\n(<+>) = 3',
    Other: 'module Other where\ntwo = 2',
  };
  const { exports } = resolve(['Prelude', 'Lib', 'Cyc'], (n) => src[n] ?? null);
  const names = (m) => exports.get(m).map((e) => `${e.name}:${e.kind}${e.parent ? `<${e.parent}` : ''}@${e.origin}`).sort();
  assert.deepEqual(names('Prelude'), ['Bool:t@Base', 'False:c<Bool@Base', 'Just:c<Maybe@Prelude', 'Maybe:t@Prelude', 'Nothing:c<Maybe@Prelude', 'True:c<Bool@Base', 'map:v@Base']);
  assert.deepEqual(names('Lib'), ['A:c<T@Lib', 'B:c<T@Lib', 'C:k@Lib', 'T:t@Lib', 'filter:v@Base', 'fld:v<T@Lib', 'm1:v<C@Lib', 'm2:v<C@Lib', 'one:v@Lib', 'two:v@Other']);
  // Cyc imports Base, which imports Cyc: Base's map still reaches it.
  assert.deepEqual(names('Cyc'), ['cyc:v@Cyc', 'map:v@Base']);
});

test('the file is what render writes', () => {
  // A hand edit shows here even without the sources.
  assert.equal(render(data), fs.readFileSync(OUT, 'utf8'));
});
