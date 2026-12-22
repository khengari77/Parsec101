// The grammar editor's suggestions (codemirror.js adds them to the Haskell
// editor only). Local and synchronous: the names come from the grammar's own
// text and from complete-data.js, the exports of each module a grammar may
// import, made by ui/scripts/complete-data.mjs.
//
// What is offered, best first:
//   0. the grammar's own top-level names, with their signatures;
//   1. what its Parsec imports bring in;
//   2. what the Prelude (unless NoImplicitPrelude) and its other imports bring in;
//   3. keywords.
// Import lists, `hiding` and `qualified ... as P` count: after `P.` only
// P's names are offered. On an import line: module names, the words
// qualified, as and hiding, and inside its list the module's exports.
// Nothing in comments, pragmas, strings or character literals. Operators
// are not offered.
//
// The list opens after two letters of a name, at once after a known
// qualifier, and on Ctrl-Space. Up/Down move, Enter or Tab take the
// selected name, Esc closes the list (and goes no further: the page's own
// Esc waits for the next one). Enter on a name typed out in full is a new
// line. Tab with no list open indents, as before.

import {
  autocompletion, acceptCompletion, closeCompletion, completionStatus, moveCompletionSelection,
  selectedCompletion, startCompletion,
} from '@codemirror/autocomplete';
import { Direction, EditorView, keymap } from '@codemirror/view';
import { Prec } from '@codemirror/state';
import { tokenize, contextAt, readHeader, localDefs, firstSentence, selectImport } from './hs-scan.js';
import DATA from './complete-data.js';

export const KEYWORDS = [
  'case', 'class', 'data', 'default', 'deriving', 'do', 'else', 'if', 'import', 'in', 'infix', 'infixl',
  'infixr', 'instance', 'let', 'module', 'newtype', 'of', 'then', 'type', 'where',
];
const IMPORT_WORDS = ['qualified', 'as', 'hiding'];

/** The most options one list holds: past this, more letters narrow it. */
const MAX_OPTIONS = 200;
/** A signature in the list is cut to this many characters; the panel beside it has all of it. */
const DETAIL_MAX = 40;

/**
 * @typedef {{ name: string, kind: 'v' | 'c' | 't' | 'k' | 'keyword' | 'module', sig: string | null,
 *   doc: string, module: string | null, tier: number }} Candidate
 * `kind`: a value, constructor, type or class (as in complete-data.js), a
 * keyword, or a module name. `module`: the import that brings it in (null
 * for the grammar's own names, keywords and module names).
 * @typedef {Candidate & { match: { cls: number, ranges: number[] } }} Option
 * @typedef {{ i: number, name: string, kind: 'v' | 'c' | 't' | 'k', sig: string | null, doc: string,
 *   parent: string, origin: string }} Entity
 */

export const isParsecModule = (m) => m === 'Text.Parsec' || m.startsWith('Text.Parsec.')
  || m === 'Text.ParserCombinators.Parsec' || m.startsWith('Text.ParserCombinators.Parsec.');
const isName = (n) => /^[\p{L}_][\p{L}\p{N}_']*$/u.test(n);
const KIND = /** @type {const} */ ({ value: 'v', constructor: 'c', type: 't', class: 'k' });

/** @type {WeakMap<object, Map<string, Map<string, Entity> | null>>} */
const tables = new WeakMap();
/** A module's exports from `data`, as selectImport takes them; null for a module it doesn't have. */
function moduleTable(data, mod) {
  let per = tables.get(data);
  if (!per) tables.set(data, (per = new Map()));
  if (per.has(mod)) return per.get(mod) || null;
  const list = data.exports[mod];
  /** @type {Map<string, Entity> | null} */
  let out = null;
  if (list) {
    out = new Map();
    for (const i of list) {
      const [name, kind, sig, doc, parent, origin] = data.entities[i];
      out.set(`${kind === 'v' || kind === 'c' ? 'v' : 't'}:${name}`, { i, name, kind, sig: sig || null, doc, parent, origin: data.modules[origin] });
    }
  }
  per.set(mod, out);
  return out;
}

/**
 * What a module with this header has in scope from its imports: the names
 * it can use bare, and those under each qualifier.
 * @param {ReturnType<typeof readHeader>} header
 * @param {typeof DATA} data
 * @returns {{ unq: Candidate[], qual: Map<string, Candidate[]> }}
 */
export function importScope(header, data = DATA) {
  const imports = header.imports.map((i) => ({ module: i.module, qualified: i.qualified, as: i.as, hiding: i.hiding, items: i.items }));
  if (!header.noImplicitPrelude && header.module !== 'Prelude' && !imports.some((i) => i.module === 'Prelude')) {
    imports.push({ module: 'Prelude', qualified: false, as: null, hiding: false, items: null });
  }
  /** @type {Map<number, Candidate>} */
  const unq = new Map();
  /** @type {Map<string, Map<number, Candidate>>} */
  const qual = new Map();
  /** @param {Map<number, Candidate>} map @param {number} i @param {Candidate} c */
  const put = (map, i, c) => {
    const old = map.get(i);
    if (!old || c.tier < old.tier) map.set(i, c);
  };
  for (const imp of imports) {
    const table = moduleTable(data, imp.module);
    if (!table) continue;
    const names = imp.items ? selectImport(table, imp.items, imp.hiding) : table;
    const tier = isParsecModule(imp.module) ? 1 : 2;
    const alias = imp.as || imp.module;
    let q = qual.get(alias);
    if (!q) qual.set(alias, (q = new Map()));
    for (const e of names.values()) {
      const c = { name: e.name, kind: e.kind, sig: e.sig, doc: e.doc, module: imp.module, tier };
      put(q, e.i, c);
      if (!imp.qualified) put(unq, e.i, c);
    }
  }
  return { unq: [...unq.values()], qual: new Map([...qual].map(([a, m]) => [a, [...m.values()]])) };
}

/** The last text read, and what it gave: the editor asks again on every key. */
let cache = { text: /** @type {string | null} */ (null), data: /** @type {object | null} */ (null), a: /** @type {any} */ (null) };
let scopeCache = { key: '', data: /** @type {object | null} */ (null), scope: /** @type {ReturnType<typeof importScope> | null} */ (null) };

/** The tokens, header, own names and import scope of a grammar's text. */
function analyse(text, data) {
  if (cache.text === text && cache.data === data) return cache.a;
  const tokens = tokenize(text);
  const header = readHeader(tokens);
  const key = JSON.stringify([header.module, header.noImplicitPrelude,
    header.imports.map((i) => [i.module, i.qualified, i.as, i.hiding, i.items])]);
  if (scopeCache.key !== key || scopeCache.data !== data) scopeCache = { key, data, scope: importScope(header, data) };
  /** @type {Candidate[]} */
  const locals = localDefs(text, { tokens }).filter((d) => isName(d.name)).map((d) => ({
    name: d.name, kind: KIND[d.kind], sig: d.sig, doc: firstSentence(d.doc), module: null, tier: 0,
  }));
  const a = { tokens, header, locals, scope: /** @type {ReturnType<typeof importScope>} */ (scopeCache.scope) };
  cache = { text, data, a };
  return a;
}

const isUpper = (c) => c !== c.toLowerCase() && c === c.toUpperCase();

/**
 * How `word` matches `label`: cls 0 a prefix, 1 a prefix in any case, 2 the
 * start of a word inside it (after a lower-case letter, `_` or `.`), with
 * the range of the label it matches; null for no match.
 * @param {string} label
 * @param {string} word
 * @returns {{ cls: number, ranges: number[] } | null}
 */
export function matchName(label, word) {
  if (!word) return { cls: 0, ranges: [] };
  const n = word.length;
  if (label.startsWith(word)) return { cls: 0, ranges: [0, n] };
  const lw = word.toLowerCase();
  const ll = label.toLowerCase();
  if (ll.startsWith(lw)) return { cls: 1, ranges: [0, n] };
  for (let i = 1; i + n <= label.length; i++) {
    const p = label[i - 1];
    const boundary = p === '_' || p === '.' || (isUpper(label[i]) && !isUpper(p));
    if (boundary && ll.startsWith(lw, i)) return { cls: 2, ranges: [i, i + n] };
  }
  return null;
}

/** `cands` that match `word`, best first, at most MAX_OPTIONS. @returns {Option[]} */
function rank(cands, word) {
  /** @type {Option[]} */
  const out = [];
  const seen = new Set();
  for (const c of cands) {
    const match = matchName(c.name, word);
    if (!match) continue;
    const id = `${c.name}\0${c.kind}\0${c.sig}\0${c.module}`;
    if (seen.has(id)) continue;
    seen.add(id);
    out.push({ ...c, match });
  }
  out.sort((a, b) => a.match.cls - b.match.cls || a.tier - b.tier || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  return out.slice(0, MAX_OPTIONS);
}

// The qualifier (`P.`, `Text.Parsec.`) and the name being typed just before the caret.
const WORD = /(?<![\p{L}\p{N}_'.])((?:\p{Lu}[\p{L}\p{N}_']*\.)*)([\p{L}_][\p{L}\p{N}_']*)?$/u;
const IMPORT_MODULE = /^\s*import\s+(qualified\s+)?(?:"[^"]*"\s+)?(\p{Lu}[\p{L}\p{N}_'.]*|[a-z]*)$/u;
const IMPORT_AFTER = /^\s*import\s+(?:qualified\s+)?(?:"[^"]*"\s+)?\p{Lu}[\p{L}\p{N}_'.]*\s+(?:qualified\s+)?(?:as\s+(\S*)|([a-z]*))$/u;

/**
 * What to offer at `pos` in `text`: `{ from, options }`, the options for the
 * text from `from` to `pos`; or `{ reason }` when there is nothing to offer
 * there ('comment', 'string', 'char', 'short' for a name not yet two
 * letters long, 'qualifier' for one no import makes, 'import', 'none').
 * @param {string} text
 * @param {number} pos
 * @param {{ explicit?: boolean, data?: typeof DATA }} [opts] explicit: asked for (Ctrl-Space)
 * @returns {{ from: number, options: Option[] } | { reason: string }}
 */
export function suggest(text, pos, opts = {}) {
  const explicit = !!opts.explicit;
  const data = opts.data || DATA;
  const a = analyse(text, data);
  const where = contextAt(a.tokens, pos);
  if (where !== 'code') return { reason: where };
  const before = text.slice(text.lastIndexOf('\n', pos - 1) + 1, pos);
  const m = WORD.exec(before) || ['', '', ''];
  const qual = m[1].slice(0, -1);
  const word = m[2] || '';
  const enough = explicit || word.length >= 2;
  /** @param {Candidate[]} cands @param {string} w @param {number} from */
  const offer = (cands, w, from) => {
    const options = rank(cands, w);
    return options.length ? { from, options } : { reason: 'none' };
  };

  // Inside an import's list: that module's exports.
  const imp = a.header.imports.find((i) => i.listFrom !== null && i.listFrom <= pos
    && (pos < i.end || (pos === i.end && !i.listClosed) || (!i.listClosed && /^\s*$/.test(text.slice(i.end, pos)))));
  if (imp) {
    if (qual || !enough) return { reason: qual ? 'import' : 'short' };
    const table = moduleTable(data, imp.module);
    if (!table) return { reason: 'none' };
    const tier = isParsecModule(imp.module) ? 1 : 2;
    return offer([...table.values()].map((e) => ({ name: e.name, kind: e.kind, sig: e.sig, doc: e.doc, module: imp.module, tier })), word, pos - word.length);
  }
  // The rest of an import line: a module name, then the words after it.
  if (/^\s*import\b/.test(before)) {
    const mm = IMPORT_MODULE.exec(before);
    if (mm) {
      const typed = mm[2];
      if (!explicit && typed.length < 2) return { reason: 'short' };
      /** @type {Candidate[]} */
      const cands = Object.keys(data.exports).map((name) => ({ name, kind: 'module', sig: null, doc: '', module: null, tier: 2 }));
      if (!mm[1]) cands.push({ name: 'qualified', kind: 'keyword', sig: null, doc: '', module: null, tier: 3 });
      return offer(cands, typed, pos - typed.length);
    }
    const after = IMPORT_AFTER.exec(before);
    if (!after || after[1] !== undefined) return { reason: 'import' };
    if (!enough) return { reason: 'short' };
    return offer(IMPORT_WORDS.map((name) => ({ name, kind: 'keyword', sig: null, doc: '', module: null, tier: 3 })), word, pos - word.length);
  }

  if (qual) {
    const cands = a.scope.qual.get(qual);
    if (!cands) return { reason: 'qualifier' };
    return offer(cands, word, pos - word.length);
  }
  if (!enough) return { reason: 'short' };
  // The grammar's own names, but not the very word being typed: on a line of
  // its own it reads as a definition of itself.
  const self = (c) => c.name === word && a.tokens.filter((t) => t.k === 'id' && t.name === word && !t.qual).length <= 1;
  /** @type {Candidate[]} */
  const kws = KEYWORDS.map((name) => ({ name, kind: 'keyword', sig: null, doc: '', module: null, tier: 3 }));
  return offer([...a.locals.filter((c) => !self(c)), ...a.scope.unq, ...kws], word, pos - word.length);
}

/** The short text beside a name in the list: its type cut to DETAIL_MAX, a type's or class's head. */
export function detailOf(c) {
  if (c.kind === 'keyword') return 'keyword';
  if (!c.sig) return null;
  return c.sig.length <= DETAIL_MAX ? c.sig : `${c.sig.slice(0, DETAIL_MAX - 1).trimEnd()}…`;
}

const ICON = { v: 'function', c: 'constant', t: 'type', k: 'class', keyword: 'keyword', module: 'namespace' };

/** The panel beside the list: the whole signature, the first sentence of its doc, where it is from. */
function infoDom(completion) {
  const c = /** @type {Option} */ (completion.p101);
  const dom = document.createElement('div');
  dom.className = 'p101-complete-info';
  const sig = dom.appendChild(document.createElement('div'));
  sig.className = 'p101-sig';
  if (c.kind === 't' || c.kind === 'k') {
    const ty = sig.appendChild(document.createElement('span'));
    ty.className = 'p101-sig-type';
    ty.textContent = c.sig || c.name;
  } else {
    const name = sig.appendChild(document.createElement('bdi'));
    name.className = 'p101-sig-name';
    name.textContent = c.name;
    if (c.sig) {
      sig.append(' ');
      const op = sig.appendChild(document.createElement('span'));
      op.className = 'p101-sig-op';
      op.textContent = '::';
      sig.append(' ');
      const ty = sig.appendChild(document.createElement('span'));
      ty.className = 'p101-sig-type';
      ty.textContent = c.sig;
    }
  }
  if (c.doc) {
    const doc = dom.appendChild(document.createElement('p'));
    doc.className = 'p101-complete-doc';
    doc.textContent = c.doc;
  }
  const meta = dom.appendChild(document.createElement('div'));
  meta.className = 'p101-tooltip-meta';
  meta.textContent = c.module ? `from ${c.module}` : 'in this grammar';
  return dom;
}

/** @param {Option} c */
function toCompletion(c) {
  return {
    label: c.name,
    detail: detailOf(c) ?? undefined,
    type: c.kind === 'v' && c.sig && !c.sig.includes('->') ? 'variable' : ICON[c.kind],
    info: c.kind === 'keyword' || c.kind === 'module' ? undefined : infoDom,
    p101: c,
  };
}

// Each query's count and outcome, on the editor's DOM as data-p101-suggest,
// so a test can wait for a query that offered nothing.
let queries = 0;
/** @param {import('@codemirror/autocomplete').CompletionContext} context */
function source(context) {
  const { state, pos, explicit } = context;
  const r = state.readOnly ? { reason: 'readonly' } : suggest(state.doc.toString(), pos, { explicit });
  queries++;
  if (context.view) context.view.dom.setAttribute('data-p101-suggest', `${queries} ${'options' in r ? r.options.length : r.reason}`);
  if (!('options' in r)) return null;
  return {
    from: r.from,
    to: pos,
    filter: false,
    options: r.options.map(toCompletion),
    getMatch: (completion) => /** @type {Option} */ (completion.p101).match.ranges,
  };
}

/** The name before the caret as typed, with its qualifier and without. */
function typedWord(state) {
  const pos = state.selection.main.head;
  const line = state.doc.lineAt(pos);
  const m = WORD.exec(line.text.slice(0, pos - line.from));
  return m ? [m[2] || '', m[1] + (m[2] || '')] : ['', ''];
}

/** Takes the selected name; with `exactFalls`, a name typed out in full leaves the key to the editor. */
const accept = (exactFalls) => (view) => {
  if (completionStatus(view.state) !== 'active') return false;
  const sel = selectedCompletion(view.state);
  if (!sel) return false;
  if (exactFalls && typedWord(view.state).includes(sel.label)) {
    closeCompletion(view);
    return false;
  }
  return acceptCompletion(view);
};

/** Esc closes an open list and stops there; one still being worked out is dropped, and Esc goes on. */
function escape(view) {
  const status = completionStatus(view.state);
  if (!status) return false;
  closeCompletion(view);
  return status === 'active';
}

const completeKeymap = [
  { key: 'Ctrl-Space', run: startCompletion },
  { mac: 'Alt-`', run: startCompletion },
  { key: 'Escape', run: escape, stopPropagation: true },
  { key: 'ArrowDown', run: moveCompletionSelection(true) },
  { key: 'ArrowUp', run: moveCompletionSelection(false) },
  { key: 'PageDown', run: moveCompletionSelection(true, 'page') },
  { key: 'PageUp', run: moveCompletionSelection(false, 'page') },
  { key: 'Enter', run: accept(true) },
  { key: 'Tab', run: accept(false) },
];

/**
 * Where the panel goes. Beside the list, as CodeMirror puts it, when it fits
 * there; else (a phone) right below the list, or above it when there is more
 * room there, as wide as the list and scrolling past the room it has.
 * CodeMirror's own narrow place lays it over the list's other options, and
 * ends a border and a rounding past the window's edge.
 */
export function positionInfo(view, list, option, info, space, tooltip) {
  const rtl = view.textDirection === Direction.RTL;
  const spaceLeft = list.left - space.left, spaceRight = space.right - list.right;
  const width = info.right - info.left, height = info.bottom - info.top;
  const scaleX = (list.right - list.left) / tooltip.offsetWidth || 1;
  const scaleY = (list.bottom - list.top) / tooltip.offsetHeight || 1;
  let left = rtl;
  if (left && spaceLeft < Math.min(width, spaceRight)) left = false;
  else if (!left && spaceRight < Math.min(width, spaceLeft)) left = true;
  const beside = left ? spaceLeft : spaceRight;
  if (width <= beside) {
    const top = Math.max(space.top, Math.min(option.top, space.bottom - height)) - list.top;
    return {
      style: `top: ${top / scaleY}px; max-width: ${Math.min(400, beside) / scaleX}px`,
      class: `cm-completionInfo-${left ? 'left' : 'right'}`,
    };
  }
  const below = space.bottom - list.bottom, above = list.top - space.top;
  const down = below >= height || below >= above;
  const room = Math.max(0, Math.floor((down ? below : above) - 4) / scaleY);
  return {
    style: `${down ? 'top' : 'bottom'}: 100%; left: ${-tooltip.clientLeft}px; width: ${tooltip.offsetWidth}px; `
      + `max-width: none; max-height: ${room}px; overflow-y: auto`,
    class: `cm-completionInfo-${down ? 'below' : 'above'}`,
  };
}

// The design tokens (ui/style/theme.css), as the rest of the editor.
// `&.cm-editor` outweighs CodeMirror's own light and dark rules.
const completeTheme = EditorView.theme({
  '&.cm-editor .cm-tooltip.cm-tooltip-autocomplete': {
    borderRadius: 'var(--p101-radius-md)', boxShadow: 'var(--p101-shadow-2)',
  },
  '&.cm-editor .cm-tooltip.cm-tooltip-autocomplete > ul': {
    fontFamily: 'var(--p101-font-mono)', fontSize: 'var(--p101-text-sm)', maxHeight: '15em',
    minWidth: 'min(12em, calc(100vw - 16px))', maxWidth: 'min(560px, calc(100vw - 16px))',
    borderRadius: 'inherit',
  },
  '&.cm-editor .cm-tooltip.cm-tooltip-autocomplete > ul > li': { padding: '2px var(--p101-space-2)', lineHeight: '1.5' },
  '&.cm-editor .cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]': {
    background: 'var(--p101-accent-soft)', color: 'var(--p101-text)',
  },
  '&.cm-editor .cm-completionMatchedText': { textDecoration: 'none', fontWeight: 'var(--p101-weight-bold)', color: 'var(--p101-accent)' },
  '&.cm-editor .cm-completionDetail': { color: 'var(--p101-text-muted)', fontStyle: 'normal', marginLeft: 'var(--p101-space-3)' },
  '&.cm-editor .cm-completionIcon': { color: 'var(--p101-text-faint)', opacity: '1' },
  '&.cm-editor .cm-tooltip.cm-completionInfo': {
    backgroundColor: 'var(--p101-surface)', color: 'var(--p101-text)', border: 'var(--p101-hairline)',
    borderRadius: 'var(--p101-radius-md)', boxShadow: 'var(--p101-shadow-2)',
    padding: 'var(--p101-space-2) var(--p101-space-3)', fontFamily: 'var(--p101-font-ui)', fontSize: 'var(--p101-text-sm)',
    whiteSpace: 'normal',
  },
  '.p101-complete-info': { display: 'grid', gap: 'var(--p101-space-1)' },
  '.p101-complete-info .p101-sig': { fontSize: 'var(--p101-text-sm)', whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
  '.p101-complete-doc': { margin: '0' },
});

/** The suggestions, for the Haskell editor. */
export function p101Completion() {
  return [
    autocompletion({ override: [source], defaultKeymap: false, tooltipClass: () => 'p101-complete', maxRenderedOptions: 60, positionInfo }),
    Prec.highest(keymap.of(completeKeymap)),
    completeTheme,
  ];
}
