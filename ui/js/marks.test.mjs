// buildMarks merges the span layer and the top layer into one sorted set.
// The two layers reach the editor one after the other (setSpans, setMarks),
// so for a moment one of them can come from the trace before: the same
// data-span key can then name a span that starts somewhere else.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Text } from '@codemirror/state';
import { Decoration } from '@codemirror/view';
import { buildMarks, spanLayer } from './codemirror.js';

const doc = Text.of(['0123456789']);
/** @param {number} from @param {number} to @param {string} [key] @param {string} [cls] */
const mark = (from, to, key, cls = 'span') => ({
  from, to, key,
  deco: Decoration.mark(key === undefined ? { class: cls } : { class: cls, attributes: { 'data-span': key } }),
});
/** @param {import('@codemirror/state').RangeSet<Decoration>} set */
const list = (set) => {
  /** @type {[number, number, string][]} */
  const out = [];
  set.between(0, doc.length, (from, to, d) => { out.push([from, to, d.spec.class]); });
  return out;
};

test('a top mark takes the place of the span it marks', () => {
  const spans = spanLayer([mark(0, 9, '0'), mark(1, 3, '1'), mark(4, 6, '2')]);
  assert.deepEqual(list(buildMarks(doc, spans, [mark(4, 6, '2', 'sel')])),
    [[0, 9, 'span'], [1, 3, 'span'], [4, 6, 'sel']]);
});

test('a top mark from another trace, whose key starts elsewhere, does not break the order', () => {
  const spans = spanLayer([mark(0, 9, '0'), mark(2, 3, '1'), mark(4, 6, '2')]);
  for (const top of [[mark(1, 2, '2', 'sel')], [mark(5, 7, '1', 'sel')], [mark(0, 1, '2', 'sel'), mark(8, 9, '0', 'hover')]]) {
    const got = list(buildMarks(doc, spans, top));
    const sorted = [...got].sort((a, b) => a[0] - b[0]);
    assert.deepEqual(got, sorted);
    // Every top mark is drawn, and every span the top layer doesn't stand in for.
    for (const m of top) assert.ok(got.some(([f, t, c]) => f === m.from && t === m.to && c === m.deco.spec.class), `top mark ${m.from}-${m.to}`);
    assert.equal(got.length, 3 + top.length);
  }
});
