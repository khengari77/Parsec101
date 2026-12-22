// A small Haskell scanner for the editor's suggestions (complete.js) and for
// the script that makes their tables (ui/scripts/complete-data.mjs). Pure:
// no CodeMirror, no DOM, so Node's tests and the script load it as it is.
//
// It is not a Haskell lexer to rely on for meaning (runtime/worker/guard.js
// is that one, ported from MicroHs's). It cuts text into tokens well enough
// to tell code from comments, strings and character literals, and to read a
// module's header, its imports and its top-level declarations. Offsets are
// UTF-16 code units, CodeMirror's own; `col` counts them from the start of
// the line, from 0.

/**
 * @typedef {{ k: 'id' | 'sym' | 'special' | 'string' | 'char' | 'number' | 'comment' | 'pragma' | 'cpp' | 'other',
 *   s: string, pos: number, end: number, line: number, col: number, first: boolean,
 *   qual?: string, name?: string, upper?: boolean, open?: boolean, doc?: string }} Token
 * `first`: no other token before it on its line (comments count as tokens).
 * For `id`: `qual` the qualifier without its last dot ('' for none), `name`
 * the name after it (an operator for a qualified operator, `P.<|>`), `upper`
 * when the name starts with a capital. `open`: a string, character literal or
 * block comment that runs off the end. `doc`: for a comment, '|' or '^' when
 * it is a Haddock comment of that kind.
 */

const SYMBOL_ASCII = '!#$%&*+./<=>?@\\^|-~:';
const SPECIAL = '(),;[]`{}';

/** @param {string} c one code point */
function isSymbol(c) {
  if (SYMBOL_ASCII.includes(c)) return true;
  return c > '\x7f' && /[\p{S}\p{Pc}\p{Pd}\p{Po}]/u.test(c) && !SPECIAL.includes(c) && c !== '"' && c !== "'" && c !== '_';
}
/** @param {string} c */
const isIdStart = (c) => (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c === '_' || (c > '\x7f' && /\p{L}/u.test(c));
/** @param {string} c */
const isIdChar = (c) => isIdStart(c) || (c >= '0' && c <= '9') || c === "'" || (c > '\x7f' && /[\p{N}\p{M}]/u.test(c));
/** @param {string} c */
const isUpper = (c) => (c >= 'A' && c <= 'Z') || (c > '\x7f' && /\p{Lu}|\p{Lt}/u.test(c));

/** The code point at `i` of `s`, as a string (one or two code units), or ''. */
function at(s, i) {
  const c = s.codePointAt(i);
  return c === undefined ? '' : String.fromCodePoint(c);
}

const NUMBER = /0[xX][0-9a-fA-F_]+|0[oO][0-7_]+|0[bB][01_]+|[0-9][0-9_]*(?:\.[0-9][0-9_]*)?(?:[eE][+-]?[0-9]+)?/y;

/**
 * The tokens of `text`. `opts.cpp`: a line that starts with `#` is a C
 * preprocessor line (k 'cpp'), as in a library source.
 * @param {string} text
 * @param {{ cpp?: boolean }} [opts]
 * @returns {Token[]}
 */
export function tokenize(text, opts = {}) {
  /** @type {Token[]} */
  const out = [];
  const n = text.length;
  let i = 0;
  let line = 0;
  let lineStart = 0;
  let lineHasToken = false;
  /** @param {Token['k']} k @param {number} from @param {number} to @param {object} [extra] */
  const push = (k, from, to, extra) => {
    /** @type {Token} */
    const t = { k, s: text.slice(from, to), pos: from, end: to, line, col: from - lineStart, first: !lineHasToken, ...extra };
    out.push(t);
    lineHasToken = true;
    return t;
  };
  /** Moves past `from..to`, counting the newlines in it. */
  const newlinesIn = (from, to) => {
    for (let j = from; j < to; j++) {
      if (text.charCodeAt(j) === 10) { line++; lineStart = j + 1; lineHasToken = false; }
    }
  };
  while (i < n) {
    const c = text[i];
    if (c === '\n') { i++; line++; lineStart = i; lineHasToken = false; continue; }
    if (c === ' ' || c === '\t' || c === '\r' || c === '\f' || c === '\v' || c === '\u00a0') { i++; continue; }
    if (opts.cpp && c === '#' && i === lineStart) {
      let j = text.indexOf('\n', i);
      if (j < 0) j = n;
      push('cpp', i, j);
      i = j;
      continue;
    }
    if (c === '{' && text[i + 1] === '-') {
      // A block comment, nested; `{-#` is a pragma.
      let depth = 1;
      let j = i + 2;
      while (j < n && depth > 0) {
        if (text[j] === '{' && text[j + 1] === '-') { depth++; j += 2; } else if (text[j] === '-' && text[j + 1] === '}') { depth--; j += 2; } else j++;
      }
      const pragma = text[i + 2] === '#';
      const extra = depth > 0 ? { open: true } : {};
      if (!pragma && text[i + 2] === '|') Object.assign(extra, { doc: '|' });
      const t = push(pragma ? 'pragma' : 'comment', i, j, extra);
      newlinesIn(i, j);
      if (t.line !== line) lineHasToken = true;
      i = j;
      continue;
    }
    if (c === '"') {
      let j = i + 1;
      let closed = false;
      while (j < n) {
        const d = text[j];
        if (d === '"') { j++; closed = true; break; }
        if (d === '\n') break;
        if (d === '\\') {
          // A gap (backslash, white space, backslash) may span lines.
          if (/\s/.test(text[j + 1] || '')) {
            let k = j + 1;
            while (k < n && /\s/.test(text[k])) k++;
            if (text[k] === '\\') { j = k + 1; continue; }
          }
          j += 2;
          continue;
        }
        j++;
      }
      if (j > n) j = n;
      const t = push('string', i, j, closed ? {} : { open: true });
      newlinesIn(i, j);
      if (t.line !== line) lineHasToken = true;
      i = j;
      continue;
    }
    if (c === "'") {
      // 'a', '\n', '\''; anything else is a quote (a promoted constructor, TH).
      if (text[i + 1] === '\\') {
        let j = i + 2;
        if (j < n && text[j] !== '\n') j++;
        while (j < n && text[j] !== "'" && text[j] !== '\n' && j - i < 12) j++;
        if (text[j] === "'") { push('char', i, j + 1); i = j + 1; continue; }
        push('char', i, j, { open: true });
        i = j;
        continue;
      }
      const ch = at(text, i + 1);
      if (ch && ch !== '\n' && text[i + 1 + ch.length] === "'") {
        push('char', i, i + 2 + ch.length);
        i += 2 + ch.length;
        continue;
      }
      if (ch === '' || ch === '\n') { push('char', i, i + 1, { open: true }); i++; continue; }
      push('other', i, i + 1);
      i++;
      continue;
    }
    if (SPECIAL.includes(c)) { push('special', i, i + 1); i++; continue; }
    const cp = at(text, i);
    if (isIdStart(cp)) {
      // A name, maybe qualified: M.N.x, M.N.T, M.<|>.
      let j = i;
      let quals = '';
      for (;;) {
        const startPart = j;
        j += at(text, j).length;
        while (j < n && isIdChar(at(text, j))) j += at(text, j).length;
        const part = text.slice(startPart, j);
        const partUpper = isUpper(at(part, 0));
        if (partUpper && text[j] === '.' && j + 1 < n) {
          const next = at(text, j + 1);
          if (isIdStart(next)) { quals += (quals ? '.' : '') + part; j++; continue; }
          if (isSymbol(next)) {
            let k = j + 1;
            while (k < n && isSymbol(at(text, k))) k += at(text, k).length;
            push('id', i, k, { qual: quals ? `${quals}.${part}` : part, name: text.slice(j + 1, k), upper: false });
            j = k;
            break;
          }
        }
        push('id', i, j, { qual: quals, name: part, upper: partUpper });
        break;
      }
      i = j;
      continue;
    }
    if (c >= '0' && c <= '9') {
      NUMBER.lastIndex = i;
      const m = NUMBER.exec(text);
      const j = m ? i + m[0].length : i + 1;
      push('number', i, j);
      i = j;
      continue;
    }
    if (isSymbol(cp)) {
      let j = i;
      while (j < n && isSymbol(at(text, j))) j += at(text, j).length;
      const run = text.slice(i, j);
      if (run.length >= 2 && /^-+$/.test(run)) {
        // A line comment: two or more dashes and no other symbol after them.
        let e = text.indexOf('\n', i);
        if (e < 0) e = n;
        const rest = text.slice(j, e);
        const m = /^\s*([|^])/.exec(rest);
        push('comment', i, e, m ? { doc: m[1] } : {});
        i = e;
        continue;
      }
      push('sym', i, j);
      i = j;
      continue;
    }
    push('other', i, i + cp.length);
    i += cp.length;
  }
  return out;
}

/** The index of the last token that starts before `pos` (binary search), or -1. */
function lastBefore(tokens, pos) {
  let lo = 0;
  let hi = tokens.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (tokens[mid].pos < pos) { found = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return found;
}

/**
 * What the caret at `pos` is in: 'comment' (a pragma counts), 'string',
 * 'char', or 'code'. Just after a closed string, literal or block comment is
 * code; at the end of a line comment is still the comment.
 * @param {Token[]} tokens
 * @param {number} pos
 * @returns {'code' | 'comment' | 'string' | 'char'}
 */
export function contextAt(tokens, pos) {
  const i = lastBefore(tokens, pos);
  if (i < 0) return 'code';
  const t = tokens[i];
  const inside = pos < t.end || (pos === t.end && (t.open || (t.k === 'comment' && t.s.startsWith('--')) || t.k === 'cpp'));
  if (!inside) return 'code';
  if (t.k === 'comment' || t.k === 'pragma' || t.k === 'cpp') return 'comment';
  if (t.k === 'string') return 'string';
  if (t.k === 'char') return 'char';
  return 'code';
}

const isTrivia = (t) => t.k === 'comment' || t.k === 'pragma' || t.k === 'cpp';

/**
 * @typedef {{ toks: Token[], raw: Token[], doc: Token[] | null, start: number, end: number }} Decl
 * `toks` without comments, `raw` with them.
 */

/**
 * The top-level declarations: runs of tokens from a token at column `col`
 * that starts its line to the next such token. Each keeps the Haddock
 * comment ('|') written since the declaration before it.
 * @param {Token[]} tokens
 * @param {number} [col] the layout column of the top level (0)
 * @returns {Decl[]}
 */
export function topDecls(tokens, col = 0) {
  /** @type {Decl[]} */
  const decls = [];
  /** @type {Token[] | null} */
  let doc = null;
  /** @type {Decl | null} */
  let cur = null;
  let lastDocLine = -2;
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (isTrivia(t)) {
      if (t.k === 'comment' && t.col <= col && t.first) {
        if (t.doc === '|') { doc = [t]; lastDocLine = t.line; continue; }
        // A line comment right under a `-- |` one carries its text on.
        if (doc && t.s.startsWith('--') && t.line === lastDocLine + 1 && doc[0].s.startsWith('--')) { doc.push(t); lastDocLine = t.line; continue; }
      }
      if (cur) cur.raw.push(t);
      continue;
    }
    if (t.first && t.col <= col) {
      cur = { toks: [], raw: [], doc, start: t.pos, end: t.end };
      doc = null;
      decls.push(cur);
    }
    if (cur) { cur.toks.push(t); cur.raw.push(t); cur.end = t.end; }
  }
  return decls;
}

/** The text of Haddock comment tokens: the comment marks and the `|` or `^` taken off. */
export function docText(toks) {
  const lines = [];
  for (const t of toks) {
    let s = t.s;
    if (s.startsWith('{-')) s = s.slice(2, s.endsWith('-}') ? -2 : undefined);
    else s = s.replace(/^-+/, '');
    lines.push(...s.split('\n'));
  }
  if (lines.length) lines[0] = lines[0].replace(/^\s*[|^]/, '');
  return lines.map((l) => l.replace(/^\s?/, '')).join('\n').trim();
}

/**
 * The first sentence of a Haddock comment's text, as plain text: markup
 * taken off, code examples left out, at most `max` characters.
 * @param {string | null | undefined} doc
 * @param {number} [max]
 * @returns {string}
 */
export function firstSentence(doc, max = 200) {
  if (!doc) return '';
  const para = [];
  let code = false;
  for (const raw of doc.split('\n')) {
    const l = raw.trim();
    // `@` alone on a line opens or closes a code block; `>` starts a line of code.
    if (l === '@') { if (para.length) break; code = !code; continue; }
    if (code) continue;
    if (!l) { if (para.length) break; continue; }
    if (l.startsWith('>')) { if (para.length) break; continue; }
    para.push(l);
  }
  let s = para.join(' ')
    .replace(/@([^@]*)@/g, '$1')
    .replace(/'([A-Za-z_][\w.']*?|[!#$%&*+./<=>?@^|~:-]+)'(?![\w'])/g, '$1')
    .replace(/"([A-Z][\w]*(?:\.[A-Z][\w]*)*)"/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/\/([^/\s][^/]*?)\//g, '$1')
    .replace(/<((?:https?|ftp):[^<>\s]+)>/g, '$1')
    .replace(/\\(.)/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
  const m = /^(.*?(?<!\b(?:e\.g|i\.e|etc|cf|vs))[.!?])(?:\s|$)/.exec(s);
  if (m) s = m[1];
  if (s.length > max) {
    const cut = s.lastIndexOf(' ', max - 1);
    s = `${s.slice(0, cut > max / 2 ? cut : max - 1)}\u2026`;
  }
  return s;
}

/**
 * The Haddock comments in a declaration's tokens: `before` maps a token to
 * the `-- |` comment just before it, `after` maps one to the `-- ^` comment
 * just after it.
 * @param {Token[]} raw
 */
function docsAround(raw) {
  /** @type {Map<Token, string>} */
  const before = new Map();
  /** @type {Map<Token, string>} */
  const after = new Map();
  /** @type {Token | null} */
  let lastCode = null;
  for (let i = 0; i < raw.length; i++) {
    const t = raw[i];
    if (t.k !== 'comment' || !t.doc) { if (!isTrivia(t)) lastCode = t; continue; }
    const group = [t];
    while (raw[i + 1] && raw[i + 1].k === 'comment' && !raw[i + 1].doc && raw[i + 1].line === group[group.length - 1].line + 1 && t.s.startsWith('--')) group.push(raw[++i]);
    const text = docText(group);
    if (t.doc === '^') { if (lastCode) after.set(lastCode, text); continue; }
    let j = i + 1;
    while (raw[j] && isTrivia(raw[j])) j++;
    if (raw[j]) before.set(raw[j], text);
  }
  return { before, after };
}

/** The name an import or export list item names: `x`, `(op)` gives `op`. */
function itemName(toks, i) {
  const t = toks[i];
  if (!t) return null;
  if (t.k === 'id') return { name: t.qual ? `${t.qual}.${t.name}` : t.name, upper: !!t.upper, next: i + 1 };
  if (t.k === 'special' && t.s === '(' && toks[i + 1] && toks[i + 2] && toks[i + 2].s === ')') {
    const op = toks[i + 1];
    return { name: op.k === 'id' ? op.name : op.s, upper: op.s.startsWith(':'), next: i + 3 };
  }
  return null;
}

/**
 * @typedef {{ name: string, upper: boolean, subs?: true | string[], ns?: 'type' | 'pattern' | 'module' }} Item
 * `subs`: `T(..)` is true, `T(a, b)` the names. `ns`: `type (+)`, `pattern P`, or `module M` (exports only).
 */

/**
 * The items of an import or export list that starts at `toks[i]`, its `(`.
 * Stops at its `)`, or at the end of the tokens.
 * @param {Token[]} toks
 * @param {number} i
 * @returns {{ items: Item[], next: number, closed: boolean }}
 */
export function readList(toks, i) {
  /** @type {Item[]} */
  const items = [];
  let j = i + 1;
  while (j < toks.length) {
    const t = toks[j];
    if (t.k === 'special' && t.s === ')') return { items, next: j + 1, closed: true };
    if (t.k === 'special' && t.s === ',') { j++; continue; }
    let ns;
    // `default Num` in an export list exports no name.
    if (t.k === 'id' && !t.qual && t.name === 'default' && toks[j + 1] && toks[j + 1].k === 'id') { j += 2; continue; }
    if (t.k === 'id' && !t.qual && (t.name === 'type' || t.name === 'pattern' || t.name === 'module') && toks[j + 1] && toks[j + 1].s !== ',' && toks[j + 1].s !== ')') {
      ns = /** @type {'type' | 'pattern' | 'module'} */ (t.name);
      j++;
    }
    const it = itemName(toks, j);
    if (!it) { j++; continue; }
    /** @type {Item} */
    const item = { name: it.name, upper: it.upper || ns === 'type' };
    if (ns) item.ns = ns;
    j = it.next;
    if (toks[j] && toks[j].k === 'special' && toks[j].s === '(') {
      // T(..) or T(a, b)
      /** @type {string[]} */
      const subs = [];
      let all = false;
      j++;
      while (j < toks.length && !(toks[j].k === 'special' && toks[j].s === ')')) {
        if (toks[j].k === 'sym' && toks[j].s === '..') { all = true; j++; continue; }
        const sub = itemName(toks, j);
        if (sub) { subs.push(sub.name); j = sub.next; } else j++;
      }
      j++;
      item.subs = all ? true : subs;
    }
    items.push(item);
  }
  return { items, next: j, closed: false };
}

/**
 * @typedef {{ module: string, qualified: boolean, as: string | null, hiding: boolean, items: Item[] | null,
 *   start: number, end: number, listFrom: number | null, listClosed: boolean }} Import
 * `start`/`end`: the declaration's first and last token; `listFrom`: just
 * after the `(` of its list, if it has one.
 */

/**
 * The module header and imports of a module's tokens.
 * @param {Token[]} tokens
 * @returns {{ module: string | null, exports: Item[] | null, imports: Import[], noImplicitPrelude: boolean, topCol: number }}
 */
export function readHeader(tokens) {
  let noImplicitPrelude = false;
  for (const t of tokens) {
    if (t.k === 'pragma' && /^\{-#\s*LANGUAGE\b/i.test(t.s) && /\bNoImplicitPrelude\b/.test(t.s)) noImplicitPrelude = true;
  }
  const code = tokens.filter((t) => !isTrivia(t));
  let i = 0;
  /** @type {string | null} */
  let module = null;
  /** @type {Item[] | null} */
  let exports = null;
  let topCol = 0;
  if (code[0] && code[0].k === 'id' && !code[0].qual && code[0].name === 'module') {
    const m = code[1];
    if (m && m.k === 'id') module = m.qual ? `${m.qual}.${m.name}` : m.name;
    i = 2;
    if (code[i] && code[i].k === 'special' && code[i].s === '(') {
      const l = readList(code, i);
      exports = l.items;
      i = l.next;
    }
    while (i < code.length && !(code[i].k === 'id' && code[i].name === 'where' && !code[i].qual)) i++;
    i++;
    if (code[i]) topCol = code[i].col;
  }
  /** @type {Import[]} */
  const imports = [];
  for (; i < code.length; i++) {
    const t = code[i];
    // An import starts a line, or follows a `;` (`import qualified Prelude(); import MiniPrelude`).
    if (!(t.k === 'id' && !t.qual && t.name === 'import' && (t.first || (code[i - 1] && code[i - 1].s === ';')))) continue;
    // The declaration ends where the next one starts.
    let e = i + 1;
    while (e < code.length && !(code[e].first && code[e].col <= t.col) && code[e].s !== ';') e++;
    const d = code.slice(i, e);
    let j = 1;
    let qualified = false;
    if (d[j] && d[j].k === 'id' && d[j].name === 'qualified') { qualified = true; j++; }
    if (d[j] && d[j].k === 'string') j++; // a package name
    const m = d[j];
    if (!m || m.k !== 'id' || !m.upper) { i = e - 1; continue; }
    const name = m.qual ? `${m.qual}.${m.name}` : m.name;
    j++;
    if (d[j] && d[j].k === 'id' && d[j].name === 'qualified') { qualified = true; j++; }
    /** @type {string | null} */
    let as = null;
    if (d[j] && d[j].k === 'id' && d[j].name === 'as' && d[j + 1] && d[j + 1].k === 'id') {
      as = d[j + 1].qual ? `${d[j + 1].qual}.${d[j + 1].name}` : /** @type {string} */ (d[j + 1].name);
      j += 2;
    }
    let hiding = false;
    if (d[j] && d[j].k === 'id' && d[j].name === 'hiding') { hiding = true; j++; }
    /** @type {Item[] | null} */
    let items = null;
    let listFrom = null;
    let listClosed = false;
    if (d[j] && d[j].k === 'special' && d[j].s === '(') {
      const l = readList(d, j);
      items = l.items;
      listFrom = d[j].end;
      listClosed = l.closed;
    }
    imports.push({ module: name, qualified, as, hiding, items, start: t.pos, end: d[d.length - 1].end, listFrom, listClosed });
    i = e - 1;
  }
  return { module, exports, imports, noImplicitPrelude, topCol };
}

/**
 * What an import's list lets in from `names`, the module's exports (`v:x` for
 * values and constructors, `t:T` for types and classes): the items named, or
 * with `hiding` everything else. `T(..)` brings the names whose `parent` is
 * T and that come from T's own module; hiding `T` hides a constructor T too.
 * @template {{ name: string, parent: string, origin: unknown }} E
 * @param {Map<string, E>} names
 * @param {Item[]} items
 * @param {boolean} hiding
 * @returns {Map<string, E>}
 */
export function selectImport(names, items, hiding) {
  /** @type {Map<string, E>} */
  const out = new Map();
  for (const it of items) {
    const keys = [];
    if (it.upper || it.ns === 'type') {
      keys.push(`t:${it.name}`);
      if (hiding || it.ns === 'pattern') keys.push(`v:${it.name}`);
    } else keys.push(`v:${it.name}`);
    const t = names.get(`t:${it.name}`);
    if (t && it.subs === true) for (const [k, e] of names) if (e.parent === t.name && e.origin === t.origin) keys.push(k);
    if (Array.isArray(it.subs)) for (const s of it.subs) keys.push(`v:${s}`);
    for (const k of keys) { const e = names.get(k); if (e) out.set(k, e); }
  }
  if (!hiding) return out;
  const rest = new Map(names);
  for (const k of out.keys()) rest.delete(k);
  return rest;
}

/** `toks` as source text on one line, white space and comments squeezed out. */
export function squeeze(toks) {
  let out = '';
  let prev = null;
  for (const t of toks) {
    if (isTrivia(t)) continue;
    if (prev) {
      const gap = prev.end < t.pos;
      const tight = (prev.s === '(' || prev.s === '[') || t.s === ')' || t.s === ']' || t.s === ',';
      if (gap && !tight) out += ' ';
      else if (!gap && prev.k === t.k && t.k === 'id') out += ' ';
    }
    out += t.s;
    prev = t;
  }
  return out;
}

const DECL_KEYWORDS = new Set(['module', 'import', 'instance', 'infix', 'infixl', 'infixr', 'deriving', 'default', 'foreign', 'pattern', 'type', 'data', 'newtype', 'class']);

/** Index of the first `sym` token `s` at bracket depth 0 in toks[from..], or -1. */
function findTop(toks, s, from = 0) {
  let depth = 0;
  for (let i = from; i < toks.length; i++) {
    const t = toks[i];
    if (t.k === 'special' && (t.s === '(' || t.s === '[' || t.s === '{')) depth++;
    else if (t.k === 'special' && (t.s === ')' || t.s === ']' || t.s === '}')) depth--;
    else if (depth === 0 && t.k === 'sym' && t.s === s) return i;
  }
  return -1;
}

/** The names before `::` at the start of toks: `a, b, (op) ::`. Null when toks don't start that way. */
function sigNames(toks) {
  /** @type {string[]} */
  const names = [];
  let i = 0;
  for (;;) {
    const it = itemName(toks, i);
    if (!it || (toks[i].k === 'id' && (toks[i].qual || toks[i].upper))) return null;
    names.push(it.name);
    i = it.next;
    const t = toks[i];
    if (t && t.k === 'sym' && t.s === '::') return { names, at: i };
    if (!t || t.s !== ',') return null;
    i++;
  }
}

/** A type's tokens without a leading `forall a b .`. */
function dropForall(toks) {
  const t = toks[0];
  if (t && t.k === 'id' && !t.qual && t.name === 'forall') {
    const dot = toks.findIndex((x) => x.k === 'sym' && x.s === '.');
    if (dot > 0) return toks.slice(dot + 1);
  }
  return toks;
}

/** A type's text, with `ctx` (a class and its variables, as `Functor f`) put in front of its own context. */
function withContext(toks, ctx) {
  toks = dropForall(toks);
  if (!ctx) return squeeze(toks);
  const arrow = findTop(toks, '=>');
  if (arrow < 0) return `${ctx} => ${squeeze(toks)}`;
  const ctxToks = toks.slice(0, arrow);
  // `(Show a, Eq a)` loses its brackets; `(Show a)` and `Show (f a)` keep theirs.
  const inner = ctxToks.slice(1, -1);
  const bracketed = ctxToks[0].s === '(' && ctxToks[ctxToks.length - 1].s === ')' && depthAt(ctxToks, ctxToks.length - 1) === 1;
  const own = bracketed && splitTop(inner, ',').length > 1 ? squeeze(inner) : squeeze(ctxToks);
  return `(${ctx}, ${own}) => ${squeeze(toks.slice(arrow + 1))}`;
}

/** The argument types of a constructor, `!Int (Maybe a) [b]` giving three. */
function argTypes(toks) {
  /** @type {string[]} */
  const out = [];
  for (let i = 0; i < toks.length; i++) {
    const t = toks[i];
    if (t.k === 'sym' && (t.s === '!' || t.s === '~')) continue;
    if (t.k === 'special' && (t.s === '(' || t.s === '[')) {
      let depth = 0;
      let j = i;
      for (; j < toks.length; j++) {
        if (toks[j].s === '(' || toks[j].s === '[') depth++;
        else if (toks[j].s === ')' || toks[j].s === ']') { depth--; if (depth === 0) break; }
      }
      out.push(squeeze(toks.slice(i, j + 1)));
      i = j;
      continue;
    }
    out.push(t.s);
  }
  return out;
}

/** toks split at `sep` where no bracket is open. */
function splitTop(toks, sep) {
  /** @type {Token[][]} */
  const parts = [[]];
  let depth = 0;
  for (const t of toks) {
    if (t.k === 'special' && (t.s === '(' || t.s === '[' || t.s === '{')) depth++;
    else if (t.k === 'special' && (t.s === ')' || t.s === ']' || t.s === '}')) depth--;
    if (depth === 0 && t.s === sep && (t.k === 'sym' || t.k === 'special')) { parts.push([]); continue; }
    parts[parts.length - 1].push(t);
  }
  return parts;
}

/**
 * @typedef {{ name: string, kind: 'value' | 'type' | 'class' | 'constructor', sig: string | null, parent?: string, doc?: string }} Def
 * `sig`: a value's or constructor's type; for a type or class, its head
 * (`data Maybe a`, `type String = [Char]`, `class Functor f`). `parent`: the
 * type or class a constructor, field or method belongs to. `doc`: its
 * Haddock comment's text.
 */

/**
 * The names a module defines at its top level, in order. Operators are
 * there too, with their names (`<|>`); instances are not.
 * @param {string} text
 * @param {{ tokens?: Token[], cpp?: boolean }} [opts] `tokens`: tokenize(text), if already made
 * @returns {Def[]}
 */
export function localDefs(text, opts = {}) {
  const tokens = opts.tokens || tokenize(text, { cpp: opts.cpp });
  const head = readHeader(tokens);
  /** @type {Map<string, Def>} */
  const defs = new Map();
  /** @param {string} name @param {Def['kind']} kind @param {string | null} sig @param {string} [parent] @param {string} [doc] */
  const add = (name, kind, sig, parent, doc) => {
    if (!name) return;
    const key = `${kind === 'value' || kind === 'constructor' ? 'v' : 't'}:${name}`;
    const old = defs.get(key);
    if (old) {
      if (!old.sig && sig) old.sig = sig;
      if (!old.doc && doc) old.doc = doc;
      return;
    }
    /** @type {Def} */
    const d = { name, kind, sig };
    if (parent) d.parent = parent;
    if (doc) d.doc = doc;
    defs.set(key, d);
  };
  for (const d of topDecls(tokens, head.topCol)) {
    const toks = d.toks;
    const t0 = toks[0];
    const doc = d.doc ? docText(d.doc) : undefined;
    const kw = t0.k === 'id' && !t0.qual ? t0.name : '';
    if (kw === 'data' || kw === 'newtype') {
      if (toks[1] && toks[1].k === 'id' && (toks[1].name === 'family' || toks[1].name === 'instance')) continue;
      const eq = findTop(toks, '=');
      let where = toks.findIndex((t) => t.k === 'id' && !t.qual && t.name === 'where');
      if (eq >= 0 && where > eq) where = -1;
      let headEnd = eq >= 0 ? eq : where >= 0 ? where : toks.length;
      const der = toks.findIndex((t, i) => i < headEnd && t.k === 'id' && t.name === 'deriving');
      if (der > 0) headEnd = der;
      let hs = toks.slice(1, headEnd);
      const ctx = findTop(hs, '=>');
      if (ctx >= 0) hs = hs.slice(ctx + 1);
      const tn = hs[0];
      if (!tn || tn.k !== 'id' || !tn.upper) continue;
      const result = squeeze(hs);
      add(tn.name, 'type', `${kw} ${result}`, undefined, doc);
      const { before, after } = docsAround(d.raw);
      if (eq >= 0) {
        let body = toks.slice(eq + 1);
        const dv = body.findIndex((t, i) => t.k === 'id' && !t.qual && t.name === 'deriving' && depthAt(body, i) === 0);
        if (dv >= 0) body = body.slice(0, dv);
        for (let alt of splitTop(body, '|')) {
          if (alt[0] && alt[0].k === 'id' && alt[0].name === 'forall') {
            const dot = alt.findIndex((x) => x.k === 'sym' && x.s === '.');
            alt = alt.slice(dot + 1);
          }
          const ac = findTop(alt, '=>');
          if (ac >= 0) alt = alt.slice(ac + 1);
          const cn = alt[0];
          if (!cn || cn.k !== 'id' || !cn.upper || cn.qual) continue;
          const cdoc = before.get(cn) || after.get(alt[alt.length - 1]);
          if (alt[1] && alt[1].s === '{') {
            let close = alt.length;
            for (let i = 2, depth = 1; i < alt.length; i++) {
              const s = alt[i].s;
              if (alt[i].k !== 'special') continue;
              if (s === '(' || s === '[' || s === '{') depth++;
              else if ((s === ')' || s === ']' || s === '}') && --depth === 0) { close = i; break; }
            }
            const fieldsToks = alt.slice(2, close);
            /** @type {string[]} */
            const types = [];
            /** @type {Token[]} */
            let pending = [];
            for (const part of splitTop(fieldsToks, ',')) {
              // `a, b :: T` splits into `a` and `b :: T`.
              if (findTop(part, '::') < 0) { pending.push(...part, { k: 'special', s: ',', pos: 0, end: 0, line: 0, col: 0, first: false }); continue; }
              const f = [...pending, ...part];
              pending = [];
              const sn = sigNames(f);
              if (!sn) continue;
              const ft = dropForall(f.slice(sn.at + 1));
              const fdoc = before.get(f[0]) || after.get(f[f.length - 1]);
              const strict = ft[0] && ft[0].k === 'sym' && (ft[0].s === '!' || ft[0].s === '~') ? ft.slice(1) : ft;
              for (const nm of sn.names) {
                types.push(squeeze(strict));
                add(nm, 'value', `${result} -> ${squeeze(strict)}`, tn.name, fdoc);
              }
            }
            add(cn.name, 'constructor', [...types, result].join(' -> '), tn.name, cdoc);
          } else {
            add(cn.name, 'constructor', [...argTypes(alt.slice(1)), result].join(' -> '), tn.name, cdoc);
          }
        }
      } else if (where >= 0) {
        // GADT syntax: `C :: a -> T a` under `where`.
        const body = toks.slice(where + 1);
        for (let k = 0; k < body.length; k++) {
          if (!body[k].first) continue;
          /** @type {string[]} */
          const names = [];
          let j = k;
          while (body[j] && body[j].k === 'id' && body[j].upper) { names.push(/** @type {string} */ (body[j].name)); j++; if (body[j] && body[j].s === ',') j++; else break; }
          if (!names.length || !body[j] || body[j].s !== '::') continue;
          let e = j + 1;
          while (e < body.length && !(body[e].first && body[e].col <= body[k].col)) e++;
          for (const nm of names) add(nm, 'constructor', squeeze(dropForall(body.slice(j + 1, e))), tn.name, before.get(body[k]));
        }
      }
      continue;
    }
    if (kw === 'type') {
      const tn = toks[1];
      if (tn && tn.k === 'id' && tn.upper) add(tn.name, 'type', squeeze(toks), undefined, doc);
      continue;
    }
    if (kw === 'class') {
      const w = toks.findIndex((t) => t.k === 'id' && t.name === 'where');
      let hs = toks.slice(1, w < 0 ? toks.length : w);
      const fd = findTop(hs, '|');
      if (fd >= 0) hs = hs.slice(0, fd);
      const ctx = findTop(hs, '=>');
      const own = hs.slice(ctx + 1);
      const cn = own[0];
      if (!cn || cn.k !== 'id' || !cn.upper) continue;
      add(cn.name, 'class', `class ${squeeze(hs)}`, undefined, doc);
      if (w < 0) continue;
      const self = squeeze(own);
      const { before } = docsAround(d.raw);
      const body = toks.slice(w + 1);
      for (let k = 0; k < body.length; k++) {
        if (!body[k].first) continue;
        const sn = sigNames(body.slice(k));
        if (!sn) continue;
        let e = k + sn.at + 1;
        while (e < body.length && !(body[e].first && body[e].col <= body[k].col)) e++;
        for (const f of sn.names) add(f, 'value', withContext(body.slice(k + sn.at + 1, e), self), cn.name, before.get(body[k]));
      }
      continue;
    }
    if (kw === 'pattern') {
      // A pattern synonym: `pattern Empty :: Text`, `pattern Empty <- ...`.
      const pn = toks[1];
      if (pn && pn.k === 'id' && pn.upper && !pn.qual) {
        const sig = toks[2] && toks[2].s === '::' ? squeeze(dropForall(toks.slice(3))) : null;
        add(/** @type {string} */ (pn.name), 'constructor', sig, undefined, doc);
      }
      continue;
    }
    if (DECL_KEYWORDS.has(kw)) continue;
    const sn = sigNames(toks);
    if (sn) {
      const sig = squeeze(dropForall(toks.slice(sn.at + 1)));
      for (const nm of sn.names) add(nm, 'value', sig, undefined, doc);
      continue;
    }
    // An equation: `f x y = ...`, `f x | guard = ...`, ``x `op` y = ...``.
    if (t0.k !== 'id' || t0.qual || t0.upper) continue;
    const t1 = toks[1];
    let name = t0.name;
    if (t1 && t1.s === '`' && toks[2] && toks[2].k === 'id') name = toks[2].name;
    else if (t1 && t1.k === 'sym' && !['=', '|', '@', '!', '~'].includes(t1.s)) continue; // an operator's definition
    if (findTop(toks, '=') < 0 && findTop(toks, '|') < 0) continue;
    add(/** @type {string} */ (name), 'value', null, undefined, doc);
  }
  return [...defs.values()];
}

/** How many brackets are open before toks[i]. */
function depthAt(toks, i) {
  let depth = 0;
  for (let j = 0; j < i; j++) {
    const t = toks[j];
    if (t.k === 'special' && (t.s === '(' || t.s === '[' || t.s === '{')) depth++;
    else if (t.k === 'special' && (t.s === ')' || t.s === ']' || t.s === '}')) depth--;
  }
  return depth;
}
