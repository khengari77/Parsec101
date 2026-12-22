// Refuses user modules that could reach stdin, the FFI or the runtime's
// files, before compiling.
//
// The REPL and the serve loop read their input through the FFI (GETRAW, the
// ring the worker types into), so user code that reached the FFI could
// swallow the next request (#18); at this pin getLine reads C stdin, which
// is at EOF in a worker. Code that read the runtime's files could forge a
// result. A parser of type `Parsec String () a` is pure, so it
// can only get at IO through an escape hatch: unsafePerformIO and friends,
// MicroHs's `_primitive`, the FFI, the ST constructor, or the C preprocessor
// (which runs a program). This is a filter against accidents and shared
// links, not a sandbox: the sandbox is the worker itself, which has no DOM,
// and the CSP.
//
// Where the old guard guessed at Haskell with regular expressions, this one
// cuts the module into tokens exactly as MicroHs's lexer does, so a comment,
// a string or an operator ends where MicroHs says it ends. It was checked
// against src/MicroHs/Lex.hs (and hasLangCPP, MicroHs.Ident and Data.Char) at
// MicroHs 6fc2399479757960f8522bef7712ff0be20b45f4, the pin in
// spike/toolchain.env. guard-lexer.sha256 holds those files' hashes, and CI
// (ci/check-guard-lexer.sh) fails when a pin bump changes one. Then:
//   * `foreign`, `_primitive` and the unsafe names are refused wherever they
//     are tokens, in interpolated strings too;
//   * an import is allowed only from ALLOWED, a list of modules that export
//     no way into IO;
//   * `{-# LANGUAGE CPP #-}` is refused where MicroHs would see it (it runs
//     cpphs through the shell before lexing, so nothing after it can be
//     checked).
// Where MicroHs would stop with a lexical error, the module is refused
// there: nothing after it is checked, so it must not reach the compiler.
//
// Two things the lexer port cannot know are refused instead:
//   * a character this JavaScript engine does not know (general category
//     Cn), where the lexer has to ask what kind of character it is: MicroHs's
//     Unicode tables may be newer, and might call it a symbol;
//   * a module with so many `(#` that checking it would take too long
//     (MicroHs looks ahead from every `(#` for its `#)`, and from there
//     looks ahead again from each `(#` it meets, nested or not).
//
// Positions are those of the editor: lines from 1, columns counting code
// points from 1 (a tab is one column).
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  const WHY = 'is not allowed in the playground, because it could read input the runtime needs';
  // An import is refused for not being on ALLOWED, whatever the module does:
  // much of what is installed is pure, but each module's exports have to be
  // checked before it goes on the list.
  const NOT_LISTED = "isn't on the playground's list of importable modules: the Prelude, Parsec's public modules"
    + ' and some pure modules of base (the list is `ALLOWED` in runtime/worker/guard.js)';

  // Modules that export no way into IO (checked against their export lists
  // in the pinned MicroHs and in parsec-traced). Text.Parsec.Trace and
  // Text.Parsec.Prim.Internal are the tracer's own and are left out.
  const ALLOWED = new Set([
    'Prelude',
    'Control.Applicative', 'Control.Monad', 'Control.Monad.Fail', 'Control.Monad.Fix', 'Control.Monad.Zip',
    'Control.DeepSeq',
    'Data.Bifoldable', 'Data.Bifunctor', 'Data.Bitraversable', 'Data.Bits', 'Data.Bool', 'Data.Char',
    'Data.Complex', 'Data.Either', 'Data.Eq', 'Data.Fixed', 'Data.Foldable', 'Data.Foldable1', 'Data.Function',
    'Data.Functor', 'Data.Functor.Classes', 'Data.Functor.Compose', 'Data.Functor.Const',
    'Data.Functor.Identity', 'Data.Functor.Product', 'Data.Functor.Sum', 'Data.Int', 'Data.Ix', 'Data.Kind',
    'Data.List', 'Data.List.NonEmpty', 'Data.Maybe', 'Data.Monoid', 'Data.Ord', 'Data.Proxy', 'Data.Ratio',
    'Data.Semigroup', 'Data.String', 'Data.String.Interpolate', 'Data.String.Interpolate.Basic',
    'Data.String.Interpolate.ShowS', 'Data.Traversable', 'Data.Tuple', 'Data.Void', 'Data.Word',
    'Numeric', 'Numeric.Natural',
    'Text.Printf', 'Text.Read', 'Text.Show', 'Text.ParserCombinators.ReadP', 'Text.ParserCombinators.ReadPrec',
    'Text.Parsec', 'Text.Parsec.ByteString', 'Text.Parsec.ByteString.Lazy', 'Text.Parsec.Char',
    'Text.Parsec.Combinator', 'Text.Parsec.Error', 'Text.Parsec.Expr', 'Text.Parsec.Language', 'Text.Parsec.Perm',
    'Text.Parsec.Pos', 'Text.Parsec.Prim', 'Text.Parsec.String', 'Text.Parsec.Text', 'Text.Parsec.Text.Lazy',
    'Text.Parsec.Token',
    'Text.ParserCombinators.Parsec', 'Text.ParserCombinators.Parsec.Char',
    'Text.ParserCombinators.Parsec.Combinator', 'Text.ParserCombinators.Parsec.Error',
    'Text.ParserCombinators.Parsec.Expr', 'Text.ParserCombinators.Parsec.Language',
    'Text.ParserCombinators.Parsec.Perm', 'Text.ParserCombinators.Parsec.Pos',
    'Text.ParserCombinators.Parsec.Prim', 'Text.ParserCombinators.Parsec.Token',
  ]);

  // Refused by their last name part, however they are qualified.
  const UNSAFE = new Set(['unsafePerformIO', 'unsafeDupablePerformIO', 'unsafeInterleaveIO',
    'unsafeDupableInterleaveIO', 'unsafeIOToST', 'unsafeIOToSTM', 'unsafeFixIO', 'unsafeLocalState',
    'primPerformIO', 'accursedUnutterablePerformIO', '_primitive']);

  // ---- Characters, as MicroHs's Data.Char and MicroHs.Ident classify them.
  const OPER = 1, LOWER = 2, UPPER = 4, DIGIT = 8, IDENT = 16, SPACE = 32;
  const ASCII = new Uint8Array(128);
  for (const c of '@\\=+-:<>.!#$%^&*/|~?') ASCII[c.charCodeAt(0)] |= OPER;
  for (let c = 0x61; c <= 0x7a; c++) ASCII[c] |= LOWER | IDENT;
  for (let c = 0x41; c <= 0x5a; c++) ASCII[c] |= UPPER | IDENT;
  for (let c = 0x30; c <= 0x39; c++) ASCII[c] |= DIGIT | IDENT;
  ASCII[0x5f] |= LOWER | IDENT; // _ counts as lower case
  ASCII[0x27] |= IDENT; // '
  for (const c of ' \t\n\v\f\r') ASCII[c.charCodeAt(0)] |= SPACE;
  const UNKNOWN = -1;
  /** @type {Map<number, number>} */
  const seen = new Map();
  /** @param {number} c a code point */
  function classOf(c) {
    if (c < 128) return ASCII[c];
    let k = seen.get(c);
    if (k === undefined) {
      const s = String.fromCodePoint(c);
      if (/\p{Cn}/u.test(s)) k = UNKNOWN;
      else {
        k = 0;
        if (c === 0x2237 || c === 0x21d2 || c === 0x2192 || c === 0x2190 || c === 0x2200 || /[\p{S}\p{P}]/u.test(s)) k |= OPER;
        if (c > 177 && /\p{Ll}/u.test(s)) k |= LOWER | IDENT;
        if (/[\p{Lu}\p{Lt}]/u.test(s)) k |= UPPER | IDENT;
        if (/\p{Zs}/u.test(s)) k |= SPACE;
      }
      seen.set(c, k);
    }
    return k;
  }

  const NL = 10, CR = 13, TAB = 9, SP = 32, BANG = 33, DQ = 34, HASH = 35, DOLLAR = 36, SQ = 39, LPAREN = 40,
    PLUS = 43, DASH = 45, DOT = 46, ZERO = 48, BSL = 92, CARET = 94, US = 95, LBRACE = 123,
    RBRACE = 125;
  const SPEC = new Set([...'()[]{},;`'].map((c) => c.charCodeAt(0)));
  const SPEC_SING = new Set([...'=|\\@!~'].map((c) => c.charCodeAt(0)));
  /** @param {number} c */
  const tabCol = (c) => Math.floor((c + 7) / 8) * 8 + 1;
  /** @param {number} c */
  const isDec = (c) => c >= 0x30 && c <= 0x39;
  /** @param {number} c */
  const isOct = (c) => c >= 0x30 && c <= 0x37;
  /** @param {number} c */
  const isBin = (c) => c === 0x30 || c === 0x31;
  /** @param {number} c */
  const isHex = (c) => isDec(c) || (c >= 0x41 && c <= 0x46) || (c >= 0x61 && c <= 0x66);
  /** @param {number} c */
  const hexVal = (c) => (isDec(c) ? c - 0x30 : (c | 0x20) - 0x61 + 10);
  const CTL = new Set(['NUL', 'SOH', 'STX', 'ETX', 'EOT', 'ENQ', 'ACK', 'BEL', 'BS', 'HT', 'LF', 'VT', 'FF', 'CR',
    'SO', 'SI', 'DLE', 'DC1', 'DC2', 'DC3', 'DC4', 'NAK', 'SYN', 'ETB', 'CAN', 'EM', 'SUB', 'ESC', 'FS', 'GS',
    'RS', 'US', 'SP', 'DEL']);

  /** A refusal: stops the check with a diagnostic at a code point of the source. */
  class Refuse {
    /** @param {number} at @param {string} message */
    constructor(at, message) { this.at = at; this.message = message; }
  }
  // MicroHs fails here (an error thrown while lexing): the compile fails.
  class Fatal {
    /** @param {number} at @param {string} why */
    constructor(at, why) { this.at = at; this.why = why; }
  }

  /**
   * @typedef {{ id: number, cp: number[], src: number[] | null, last: number }} Text
   *   code points, and for a text cut out of another (the code in ${...})
   *   the source position of each and of its end
   * @typedef {{ k: string, v: string, qs: string[], up: boolean, s: number, e: number,
   *   key: string, l: number, c: number }} Token
   *   k is id, spec, num, qual, str, char, pragma, indent, end, error or fatal; s and e are
   *   source code points (-1 for tokens MicroHs makes up); l and c are MicroHs's location
   * @typedef {{ i: number, l: number, c: number, pend: Token[] | null, pi: number }} Place
   * @typedef {{ key: string, after: Place, end: number, rest: Closes }} CloseNode
   * @typedef {CloseNode | null} Closes
   */

  /** @param {number[]} cps */
  function fromCps(cps) {
    let out = '';
    for (let k = 0; k < cps.length; k += 4096) out += String.fromCodePoint(...cps.slice(k, k + 4096));
    return out;
  }

  /** @param {string} v @returns {Token} */
  const virtual = (v) => ({ k: 'spec', v, qs: [], up: false, s: -1, e: -1, key: '', l: 0, c: 0 });
  const TOO_MANY_INTERPS = 'there are too many `${` here for the playground to check the module';

  class Context {
    /** @param {number} n code points in the source */
    constructor(n) {
      this.steps = 0;
      this.limit = 20 * n + 100000;
      this.depth = 0;
      /** @type {number[]} where each `(#` being looked ahead from starts */
      this.hashes = [];
      this.interps = 0;
      /** @type {Map<string, { key: string, after: Place, end: number } | null>} */
      this.hashMemo = new Map();
      /** @type {Map<string, { tokens: Token[], j: number, l: number, c: number } | null>} */
      this.interpMemo = new Map();
      this.nextId = 1;
    }

    // Out of steps or of look-ahead depth: the look-ahead from `(#` is to
    // blame when there is one, as it lexes text again; else the look-ahead
    // from `${`. Look-aheads chain through every `(#` they meet, so `(# a )`
    // repeated, with nothing nested, runs out too.
    /** @param {number} at */
    tooMany(at) {
      if (!this.hashes.length) return new Refuse(at, TOO_MANY_INTERPS);
      return new Refuse(this.hashes[0], 'there are too many `(#` here for the playground to check the module');
    }

    // MicroHs's hashClose: from just after `(#`, look for an adjacent `#` `)`
    // with the parentheses between balanced.
    /** @param {Text} T @param {number} i @param {number} l @param {number} c @param {number} at */
    hashClose(T, i, l, c, at) {
      this.hashes.push(at);
      if (this.hashes.length > 200) throw this.tooMany(at);
      try {
        const s = new Stream(this, T, i, l, c);
        let p = 0;
        let t = s.next();
        for (;;) {
          if (t.k === 'end' || t.k === 'error') return null;
          if (p < 0) return null;
          if (p === 0 && t.k === 'id' && t.qs.length === 0 && t.v === '#') {
            const t2 = s.next();
            if (t2.k === 'spec' && t2.v === ')' && t2.l === t.l && t2.c === t.c + 1) {
              return { key: t.key, after: s.place(), end: t2.e };
            }
            t = t2;
            continue;
          }
          if (t.k === 'spec') { if (t.v === '(') p++; else if (t.v === ')') p--; }
          t = s.next();
        }
      } finally {
        this.hashes.pop();
      }
    }

    // MicroHs's interpSkip: from `${`, find the closing `}` and lex the code
    // between, as recLex does.
    //
    // A `${` left open is looked ahead from to the end, and then lexed on
    // as string, so each of many such would cost the rest of the module:
    // every character of that look-ahead is a step. A `${` that is closed
    // costs only what the string lexer then skips, so needs no charge.
    /** @param {Text} T @param {number} j0 @param {number} l0 @param {number} c0 */
    interp(T, j0, l0, c0) {
      const cp = T.cp, n = cp.length;
      const unclosed = () => {
        this.steps += n - j0;
        if (this.steps > this.limit) throw new Refuse(T.src ? T.src[j0] : j0, TOO_MANY_INTERPS);
        return null;
      };
      /** @type {number[]} */
      const out = [];
      /** @type {number[]} */
      const src = [];
      /** @param {number} k */
      const push = (k) => { out.push(cp[k]); src.push(T.src ? T.src[k] : k); };
      const al = l0, ac = c0 + 2;
      let l = l0, c = c0 + 2, j = j0 + 2, depth = 0;
      for (;;) {
        if (j >= n) return unclosed();
        const ch = cp[j], c1 = cp[j + 1];
        if (depth === 0 && ch === RBRACE) {
          const end = T.src ? T.src[j] : j;
          return { tokens: this.recLex(out, src, end, al, ac, T.src ? T.src[j0] : j0), j: j + 1, l, c: c + 1 };
        }
        if (ch === LBRACE && c1 === DASH) {
          push(j); push(j + 1); c += 2; j += 2;
          let d = 1;
          while (d > 0) {
            if (j >= n) return unclosed();
            const x = cp[j], y = cp[j + 1];
            if (x === LBRACE && y === DASH) { push(j); push(j + 1); c += 2; j += 2; d++; }
            else if (x === DASH && y === RBRACE) { push(j); push(j + 1); c += 2; j += 2; d--; }
            else if (x === NL) { push(j); l++; c = 1; j++; }
            else if (x === TAB) { push(j); c = tabCol(c); j++; }
            else if (x === CR) j++;
            else { push(j); c++; j++; }
          }
        } else if (ch === DASH && c1 === DASH) {
          push(j); push(j + 1); j += 2; // MicroHs doesn't count the -- here
          while (j < n && cp[j] !== NL) { push(j); c++; j++; }
        } else if (ch === LBRACE) { depth++; push(j); c++; j++; }
        else if (ch === RBRACE) { depth--; push(j); c++; j++; }
        else if (ch === DQ && c1 === DQ && cp[j + 2] === DQ) {
          push(j); push(j + 1); push(j + 2); c += 3; j += 3;
          for (;;) {
            if (j >= n) return unclosed();
            if (cp[j] === BSL && j + 1 < n) { push(j); push(j + 1); c += 2; j += 2; }
            else if (cp[j] === DQ && cp[j + 1] === DQ && cp[j + 2] === DQ) { push(j); push(j + 1); push(j + 2); c += 3; j += 3; break; }
            else { push(j); c++; j++; }
          }
        } else if (ch === DQ || ch === SQ) {
          push(j); c++; j++;
          for (;;) {
            if (j >= n) return unclosed();
            if (cp[j] === ch) { push(j); c++; j++; break; }
            if (cp[j] === BSL && j + 1 < n) { push(j); push(j + 1); c += 2; j += 2; }
            else { push(j); c++; j++; }
          }
        } else if (ch === TAB) { push(j); c = tabCol(c); j++; }
        else if (ch === NL) { push(j); l++; c = 1; j++; }
        else if (ch === CR) j++;
        else { push(j); c++; j++; }
      }
    }

    // `[TSpec '$'] ++ init (lex l s) ++ [TSpec '%']`. A lexical error at the
    // end is dropped with what follows it, as `init` drops it; an error
    // thrown while lexing comes out where MicroHs would meet it.
    /**
     * @param {number[]} cp @param {number[]} src @param {number} last
     * @param {number} l @param {number} c @param {number} at where the string is
     */
    recLex(cp, src, last, l, c, at) {
      if (++this.interps > 200) throw new Refuse(at, 'interpolated strings are nested too deeply here for the playground to check the module');
      const s = new Stream(this, { id: this.nextId++, cp, src, last }, 0, l, c);
      /** @type {Token[]} */
      const toks = [];
      for (;;) {
        let t;
        try {
          t = s.next();
        } catch (e) {
          if (!(e instanceof Fatal)) throw e;
          toks.pop();
          toks.push({ ...virtual(e.why), k: 'fatal', s: e.at });
          break;
        }
        if (t.k === 'end' || t.k === 'error') break;
        toks.push(t);
      }
      this.interps--;
      return [virtual('$'), ...toks, virtual('%')];
    }
  }

  // The tokens of one text, one at a time, as MicroHs's `lex` makes them
  // (without the layout tokens other than TIndent, which make no difference
  // here).
  class Stream {
    /** @param {Context} ctx @param {Text} T @param {number} i @param {number} l @param {number} c */
    constructor(ctx, T, i, l, c) {
      this.ctx = ctx; this.T = T; this.i = i; this.l = l; this.c = c;
      /** @type {Token[] | null} tokens to hand out before going on at i */
      this.pend = null;
      this.pi = 0;
      /** @type {Closes} the `#)` each open `(#` closes at, innermost first */
      this.closes = null;
    }

    /** @returns {Place} */
    place() { return { i: this.i, l: this.l, c: this.c, pend: this.pend, pi: this.pi }; }

    /** @param {number} j */
    src(j) { return this.T.src ? (j < this.T.src.length ? this.T.src[j] : this.T.last) : j; }

    /** @param {number} j */
    cls(j) {
      const cp = this.T.cp[j];
      const k = classOf(cp);
      if (k === UNKNOWN) {
        throw new Refuse(this.src(j), 'U+' + cp.toString(16).toUpperCase().padStart(4, '0') +
          ' is a character this browser does not know, so the playground cannot check the code around it');
      }
      return k;
    }

    /**
     * @param {string} k @param {number} a @param {number} b @param {string} v
     * @param {number} [l] @param {number} [c]
     * @returns {Token}
     */
    tok(k, a, b, v = '', l = this.l, c = this.c) {
      if (++this.ctx.steps > this.ctx.limit) throw this.ctx.tooMany(this.src(a));
      return { k, v, qs: [], up: false, s: this.src(a), e: b > a ? this.src(b - 1) + 1 : this.src(a), key: this.T.id + ':' + a, l, c };
    }

    /** @param {number} a @param {number} b */
    str(a, b) { return fromCps(this.T.cp.slice(a, b)); }

    /** @returns {Token} */
    next() {
      /** @type {Token} */
      let t;
      if (this.pend !== null) {
        t = this.pend[this.pi++];
        if (this.pi >= this.pend.length) { this.pend = null; this.pi = 0; }
      } else {
        t = this.lex();
      }
      if (t.k === 'fatal') throw new Fatal(t.s, t.v);
      const top = this.closes;
      if (top !== null && t.k === 'id' && t.key === top.key) {
        // The `#` and `)` that close the innermost `(#`.
        const a = top.after;
        this.closes = top.rest;
        this.i = a.i; this.l = a.l; this.c = a.c; this.pend = a.pend; this.pi = a.pi;
        return { ...t, k: 'spec', v: 'R', e: top.end };
      }
      return t;
    }

    /** @returns {Token} */
    lex() {
      const T = this.T, cp = T.cp, n = cp.length;
      for (;;) {
        const i = this.i;
        if (i >= n) return this.tok('end', i, i);
        const ch = cp[i], c1 = cp[i + 1];
        if (ch === SP) { this.i++; this.c++; continue; }
        if (ch === NL) { const t = this.tok('indent', i, i); this.i++; this.l++; this.c = 1; return t; }
        if (ch === CR) { this.i++; continue; }
        if (ch === TAB) { this.i++; this.c = tabCol(this.c); continue; }
        if (ch === LBRACE && c1 === DASH) {
          const t = this.nested();
          if (t) return t;
          continue;
        }
        if (ch === DASH && c1 === DASH) {
          let j = i + 2;
          while (cp[j] === DASH) j++;
          if (j >= n || !(this.cls(j) & OPER)) {
            // A line comment; MicroHs doesn't move the location until the newline.
            while (this.i < n && cp[this.i] !== NL) this.i++;
            continue;
          }
        }
        if (ch === 0x73 && c1 === DQ) {
          if (cp[i + 2] === DQ && cp[i + 3] === DQ) return this.litStr(i, i + 4, 4, 3, DQ, true);
          return this.litStr(i, i + 2, 2, 1, DQ, true);
        }
        const k0 = this.cls(i);
        if (k0 & LOWER) {
          let j = i + 1;
          while (j < n && (this.cls(j) & IDENT)) j++;
          while (cp[j] === HASH) j++;
          const t = this.tok('id', i, j, this.str(i, j));
          this.c += j - i; this.i = j;
          return t;
        }
        if (k0 & UPPER) return this.upperIdent(i);
        if (ch === ZERO && c1 !== undefined) {
          if (c1 === 0x78 || c1 === 0x58) return this.readNum(i, isHex, 2);
          if (c1 === 0x6f || c1 === 0x4f) return this.readNum(i, isOct, 2);
          if (c1 === 0x62 || c1 === 0x42) return this.readNum(i, isBin, 2);
        }
        if (k0 & DIGIT) return this.readNum(i, isDec, 0);
        if (ch === DOT && c1 !== undefined && (this.cls(i + 1) & LOWER)) return this.spec(i, 1);
        if (ch === LPAREN && c1 === HASH) return this.hashOpen(i);
        if (ch === HASH) {
          if (this.c === 1 && this.str(i + 1, i + 6) === 'line ') {
            let e = i + 6;
            while (e < n && cp[e] !== NL) e++;
            const line = this.lineDirective(i + 6, e);
            if (line !== null) { this.l = line; this.c = 1; }
            this.i = e;
            continue;
          }
          if (this.l === 1 && this.c === 1 && c1 === BANG) {
            while (this.i < n && cp[this.i] !== NL) this.i++;
            continue;
          }
        }
        if (ch === BANG && c1 === SP) {
          const t = this.tok('id', i, i + 1, '!');
          this.i += 2; this.c += 2;
          return t;
        }
        if (SPEC_SING.has(ch) && c1 !== undefined && !(this.cls(i + 1) & OPER)) return this.spec(i, 1);
        if (k0 & OPER) return this.lexOper(i);
        if (SPEC.has(ch)) return this.spec(i, 1);
        if (ch === DQ) {
          if (c1 === DQ && cp[i + 2] === DQ) return this.litStr(i, i + 3, 3, 3, DQ, false);
          return this.litStr(i, i + 1, 1, 1, DQ, false);
        }
        if (ch === SQ) return this.litStr(i, i + 1, 1, 1, SQ, false);
        return this.tok('error', i, i + 1, 'Unrecognized input');
      }
    }

    /** @param {number} i @param {number} len */
    spec(i, len) {
      const t = this.tok('spec', i, i + len, String.fromCodePoint(this.T.cp[i]));
      this.i += len; this.c += len;
      return t;
    }

    /** @param {number} i */
    lexOper(i) {
      const n = this.T.cp.length;
      let j = i + 1;
      while (j < n && (this.cls(j) & OPER)) j++;
      const t = this.tok('id', i, j, this.str(i, j));
      this.c += j - i; this.i = j;
      return t;
    }

    /** @param {number} i */
    upperIdent(i) {
      const cp = this.T.cp, n = cp.length;
      const l = this.l, c0 = this.c;
      /** @type {string[]} */
      const qs = [];
      let j = i, col = c0;
      for (;;) {
        let k = j;
        while (k < n && (this.cls(k) & IDENT)) k++;
        const ds = this.str(j, k);
        const d1 = cp[k + 1], d2 = cp[k + 2];
        if (cp[k] === DOT && d1 !== undefined && d2 !== undefined && (d1 === DQ || (d1 === 0x73 && d2 === DQ))) {
          // M."..." or M.s"...": the qualifier is a token of its own.
          const t = this.tok('qual', i, k + 1, ds, l, c0);
          t.qs = [...qs, ds];
          this.i = k + 1; this.c = col + 1 + (k - j);
          return t;
        }
        if (cp[k] === DOT && d1 !== undefined) {
          const kd = this.cls(k + 1);
          if (kd & UPPER) { qs.push(ds); col += 1 + (k - j); j = k + 1; continue; }
          if (kd & (LOWER | OPER)) {
            let m = k + 2;
            if (kd & LOWER) { while (m < n && (this.cls(m) & IDENT)) m++; while (cp[m] === HASH) m++; }
            else while (m < n && (this.cls(m) & OPER)) m++;
            const t = this.tok('id', i, m, this.str(k + 1, m), l, c0);
            t.qs = [...qs, ds];
            this.i = m; this.c = col + 1 + (k - j) + (m - k - 1);
            return t;
          }
        }
        let m = k;
        while (cp[m] === HASH) m++;
        const t = this.tok('id', i, m, this.str(j, m), l, c0);
        t.qs = qs; t.up = true;
        this.i = m; this.c = col + (m - j);
        return t;
      }
    }

    /** @param {number} i @param {(c: number) => boolean} isB @param {number} prefix */
    readNum(i, isB, prefix) {
      const cp = this.T.cp, n = cp.length;
      // readIntBase: digits with single or repeated _ between them.
      /** @param {(c: number) => boolean} isD @param {number} j0 */
      const readInt = (isD, j0) => {
        let j = j0;
        for (;;) {
          if (cp[j] === US) {
            let m = j + 1;
            while (cp[m] === US) m++;
            if (m < n && isD(cp[m])) { j = m + 1; continue; }
            break;
          }
          if (j < n && isD(cp[j])) { j++; continue; }
          break;
        }
        return j > j0 ? j : -1;
      };
      /** @param {number} j */
      const expo = (j) => {
        let k = j;
        while (cp[k] === US) k++;
        const e = cp[k], s = cp[k + 1];
        if (e === undefined) return -1;
        if ((e === 0x65 || e === 0x45) && !isB(e)) {
          if ((s === DASH || s === PLUS) && k + 2 < n && isB(cp[k + 2])) return readInt(isB, k + 2);
          if (s !== undefined && isB(s)) return readInt(isB, k + 1);
        }
        if (e === 0x70 || e === 0x50) {
          if ((s === DASH || s === PLUS) && k + 2 < n && isDec(cp[k + 2])) return readInt(isDec, k + 2);
          if (s !== undefined && isDec(s)) return readInt(isDec, k + 1);
        }
        return -1;
      };
      const r = readInt(isB, i + prefix);
      if (r < 0) {
        // 0x with no digits: the number 0, then lexing goes on at the x.
        const t = this.tok('num', i, i + 1);
        this.i = i + 1; this.c += 1;
        return t;
      }
      let end;
      if (cp[r] === DOT && r + 1 < n && isB(cp[r + 1])) {
        const r2 = readInt(isB, r + 1);
        const e = expo(r2);
        end = e >= 0 ? e : r2;
      } else {
        const e = expo(r);
        end = e >= 0 ? e : r;
      }
      while (cp[end] === HASH) end++;
      const t = this.tok('num', i, end);
      this.c += end - i; this.i = end;
      return t;
    }

    // `(#`: an unboxed tuple when its `#)` is found, otherwise `(` and an
    // operator starting with `#`.
    /** @param {number} i */
    hashOpen(i) {
      const ctx = this.ctx;
      const key = this.T.id + ':' + i + ':' + this.l + ':' + this.c;
      let r = ctx.hashMemo.get(key);
      if (r === undefined) {
        r = ctx.hashClose(this.T, i + 2, this.l, this.c + 2, this.src(i));
        ctx.hashMemo.set(key, r);
      }
      if (r === null) return this.spec(i, 1);
      const t = this.tok('spec', i, i + 2, 'L');
      this.i = i + 2; this.c += 2;
      this.closes = { key: r.key, after: r.after, end: r.end, rest: this.closes };
      return t;
    }

    // `{-`: a pragma or a block comment. Returns the pragma's token if
    // MicroHs keeps one, or an error at the end of the text.
    /** @returns {Token | null} */
    nested() {
      const cp = this.T.cp, n = cp.length;
      const i = this.i;
      let l = this.l, c = this.c + 2;
      /** @type {Token | null} */
      let made = null;
      let j = i + 2;
      if (cp[j] === HASH) {
        // pragma: the first word, upper-cased.
        let a = j + 1;
        while (a < n && (this.cls(a) & SPACE)) a++;
        let b = a;
        while (b < n && !(this.cls(b) & SPACE)) b++;
        const word = cp.slice(a, b).map((x) => { const u = String.fromCodePoint(x).toUpperCase(); return [...u].length === 1 ? u : String.fromCodePoint(x); }).join('');
        if (word === 'SOURCE') made = this.tok('pragma', i, i + 2, word, l, c);
        else if (word === 'SCC') made = this.tok('pragma', i, i + 2, word, l, c - 2);
        else if (word === 'LINE') {
          let e = b;
          while (e < n && cp[e] !== NL) e++;
          const line = this.lineDirective(b, e);
          if (line !== null) { l = line; c = 1; }
        }
      }
      // skipNest from the # (or the comment's first character), depth 1.
      let d = 1;
      while (d > 0) {
        if (j >= n) { this.i = j; this.l = l; this.c = c; return this.tok('error', i, j, 'Unclosed {- comment'); }
        const x = cp[j], y = cp[j + 1];
        if (x === LBRACE && y === DASH) { c += 2; j += 2; d++; }
        else if (x === DASH && y === RBRACE) { c += 2; j += 2; d--; }
        else if (x === NL) { l++; c = 1; j++; }
        else if (x === TAB) { c = tabCol(c); j++; }
        else if (x === CR) j++;
        else { c++; j++; }
      }
      this.i = j; this.l = l; this.c = c;
      return made;
    }

    // `#line 12 "f"` and `{-# LINE 12 "f" #-}`: the line number the next
    // line gets, less one, or null when there are no digits.
    /** @param {number} a @param {number} e */
    lineDirective(a, e) {
      const cp = this.T.cp;
      while (a < e && (this.cls(a) & SPACE)) a++;
      let b = a, v = 0;
      while (b < e && isDec(cp[b])) { v = v * 10 + cp[b] - 0x30; b++; }
      return b > a ? v - 1 : null;
    }

    // lexLitStr: a string ("", """""", s"", s"""""") or character literal,
    // from just after its opening quote.
    /**
     * @param {number} i start @param {number} j first character inside
     * @param {number} open its length @param {number} closeLen @param {number} quote
     * @param {boolean} isInterp
     */
    litStr(i, j, open, closeLen, quote, isInterp) {
      const ctx = this.ctx, T = this.T, cp = T.cp, n = cp.length;
      let l = this.l, c = this.c + open;
      const isChar = quote === SQ;
      /** @type {number[]} */
      const raw = [];
      /** @type {Token[][]} */
      const segs = [];
      /** @param {number} k */
      const atEnd = (k) => cp[k] === quote && (closeLen === 1 || (cp[k + 1] === quote && cp[k + 2] === quote));
      for (;;) {
        if (atEnd(j)) { j += closeLen; c += closeLen; break; }
        if (isInterp && cp[j] === DOLLAR && cp[j + 1] === LBRACE) {
          const key = T.id + ':' + j + ':' + l + ':' + c;
          let r = ctx.interpMemo.get(key);
          if (r === undefined) { r = ctx.interp(T, j, l, c); ctx.interpMemo.set(key, r); }
          if (r) { segs.push(r.tokens); j = r.j; l = r.l; c = r.c; continue; }
        }
        if (cp[j] === BSL && j + 1 < n && (this.cls(j + 1) & SPACE)) {
          // A gap: MicroHs doesn't count the backslash and the first space.
          j += 2;
          for (;;) {
            const g = cp[j];
            if (g === BSL) { j++; c++; break; }
            if (g === NL) { l++; c = 1; j++; }
            else if (g === TAB) { c = tabCol(c); j++; }
            else if (g === CR) j++;
            else if (g === SP) { c++; j++; }
            else { this.i = j; return this.tok('fatal', j, j, 'bad string gap'); }
          }
          continue;
        }
        if (cp[j] === BSL && cp[j + 1] === CARET && cp[j + 2] === BSL) { raw.push(BSL, CARET, BSL); j += 3; c += 3; continue; }
        if (cp[j] === BSL) { raw.push(BSL); j++; c++; }
        if (j >= n) { this.i = j; return this.tok('error', i, j, 'unterminated Char/String literal'); }
        const g = cp[j];
        if (g === NL) { l++; c = 1; } else if (g === TAB) c = tabCol(c); else if (g !== CR) c++;
        if (g !== CR) raw.push(g);
        j++;
      }
      const t0l = this.l, t0c = this.c;
      if (isChar) {
        const d = decodeChar(raw);
        if (d === 'fatal') { this.i = j; return this.tok('fatal', i, j, 'Bad \\ escape'); }
        if (d === 'error') { this.i = j; return this.tok('error', i, j, 'Illegal Char literal'); }
        while (cp[j] === HASH) { j++; c++; }
      } else if (!isInterp && cp[j] === HASH) { j++; c++; }
      const t = this.tok(isChar ? 'char' : 'str', i, j, '', t0l, t0c);
      this.i = j; this.l = l; this.c = c;
      if (isInterp) {
        /** @type {Token[]} */
        const pend = [virtual('I')];
        for (const s of segs) pend.push(...s);
        pend.push(virtual('E'));
        this.pend = pend; this.pi = 0;
      }
      return t;
    }
  }

  // Decodes a character literal as far as `[c]` forces it: 'ok' for one
  // character, 'error' for none or more (a lexical error), 'fatal' for a bad
  // escape met on the way (an error thrown).
  /** @param {number[]} rs */
  function decodeChar(rs) {
    let i = 0, count = 0;
    const len = rs.length;
    while (i < len && count < 2) {
      if (rs[i] !== BSL) { count++; i++; continue; }
      i++;
      const c = rs[i];
      if (c === undefined) return 'fatal';
      const ch = String.fromCodePoint(c);
      if ('nabfrtv'.includes(ch)) { count++; i++; }
      else if (ch === '&') i++;
      else if (ch === 'x' || ch === 'o' || isDec(c)) {
        const b = ch === 'x' ? 16 : ch === 'o' ? 8 : 10;
        if (!isDec(c)) i++;
        let r = 0;
        while (i < len && isHex(rs[i]) && hexVal(rs[i]) < b) {
          r = r * b + hexVal(rs[i]);
          if (r > 0x10ffff) return 'fatal';
          i++;
        }
        count++;
      } else if (ch === '^' && rs[i + 1] >= 0x40 && rs[i + 1] <= 0x5f) { count++; i += 2; }
      else if (CTL.has(fromCps(rs.slice(i, i + 3)))) { count++; i += 3; }
      else if (CTL.has(fromCps(rs.slice(i, i + 2)))) { count++; i += 2; }
      else if (ch === '\\' || ch === "'" || ch === '"') { count++; i++; }
      else return 'fatal';
    }
    return count === 1 ? 'ok' : 'error';
  }

  // MicroHs's hasLangCPP (src/MicroHs/Compile.hs), on the lower-cased
  // source: the code point index of the `{-#` that turns CPP on, or -1.
  /** @param {number[]} cp */
  function findCPP(cp) {
    const n = cp.length;
    /** @param {number} k */
    const lc = (k) => { const c = cp[k]; return c >= 0x41 && c <= 0x5a ? c + 32 : c; };
    /** @param {number} k @param {string} s */
    const at = (k, s) => { for (let m = 0; m < s.length; m++) if (lc(k + m) !== s.charCodeAt(m)) return false; return true; };
    let k = 0;
    while (k < n) {
      if (at(k, '{-#')) {
        const start = k;
        k += 3;
        for (;;) {
          if (k >= n) return -1;
          if (at(k, '#-}')) { k += 3; break; }
          if ((cp[k] === SP || cp[k] === 0x2c) && at(k + 1, 'cpp')) return start;
          k++;
        }
      } else if (at(k, 'module')) return -1;
      else if (at(k, '--')) { k += 2; while (k < n && cp[k] !== NL) k++; }
      else k++;
    }
    return -1;
  }

  /** @param {string} src */
  function codePoints(src) {
    /** @type {number[]} */
    const cp = [];
    for (const ch of src) {
      const c = /** @type {number} */ (ch.codePointAt(0));
      cp.push(c >= 0xd800 && c <= 0xdfff ? 0xfffd : c); // a lone surrogate is written out as U+FFFD
    }
    return cp;
  }

  // A lexical error. MicroHs should fail here too, so refusing costs nothing
  // when the port is right, and closes the hole when it is wrong: nothing
  // after this point is checked.
  /** @param {number} at @param {string} why MicroHs's words for it */
  const unreadable = (at, why) => ({ at, message: 'MicroHs cannot read the module from here (' + why + '), so the playground cannot check it' });

  /**
   * Lexes the module as MicroHs does and checks its tokens.
   * @param {number[]} cp
   */
  function scan(cp) {
    const ctx = new Context(cp.length);
    const main = new Stream(ctx, { id: 0, cp, src: null, last: cp.length }, 0, 1, 1);
    /** @type {{ at: number, message: string }[]} */
    const found = [];
    const kept = new Uint8Array(cp.length);
    /** @type {Token | null} */
    let importAt = null;
    /** @type {Token | null} */
    let prev = null;
    for (;;) {
      let t;
      try {
        t = main.next();
      } catch (e) {
        if (e instanceof Refuse) found.push({ at: e.at, message: e.message });
        else if (e instanceof Fatal) found.push(unreadable(e.at, e.why));
        else throw e;
        break;
      }
      if (t.k === 'end') break;
      if (t.k === 'error') { found.push(unreadable(t.s, t.v)); break; }
      if ((t.k === 'id' || t.k === 'num' || t.k === 'qual' || t.k === 'spec') && t.s >= 0) kept.fill(1, t.s, t.e);
      if (t.k === 'indent' || t.s < 0) continue;
      if (importAt !== null) {
        if (t.k === 'pragma' || (t.k === 'id' && t.qs.length === 0 && t.v === 'qualified')) continue;
        if (t.k === 'id' && t.up) {
          const name = [...t.qs, t.v].join('.');
          if (!ALLOWED.has(name)) found.push({ at: t.s, message: 'importing `' + name + '` ' + NOT_LISTED });
          importAt = null;
          prev = t;
          continue;
        }
        found.push({ at: importAt.s, message: '`import` must be followed by a module name' });
        importAt = null;
      }
      if (t.k === 'id') {
        const bare = t.qs.length === 0;
        if (bare && t.v === 'foreign') found.push({ at: t.s, message: '`foreign` ' + WHY });
        else if (UNSAFE.has(t.v)) found.push({ at: t.s, message: '`' + t.v + '` ' + WHY });
        else if (bare && t.v === 'import' && !(prev && prev.k === 'id' && prev.qs.length === 0 && prev.v === 'foreign')) importAt = t;
      }
      prev = t;
    }
    return { found, kept };
  }

  /** @param {number[]} cp @returns {(at: number) => { line: number, column: number }} */
  function positions(cp) {
    const starts = [0];
    for (let k = 0; k < cp.length; k++) if (cp[k] === NL) starts.push(k + 1);
    return (at) => {
      let lo = 0, hi = starts.length - 1;
      while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (starts[mid] <= at) lo = mid; else hi = mid - 1; }
      return { line: lo + 1, column: at - starts[lo] + 1 };
    };
  }

  /**
   * The source with everything but code (comments, pragmas, strings,
   * character literals, and code MicroHs would never reach) replaced by
   * spaces, keeping newlines and the length.
   * @param {string} src
   */
  function blank(src) {
    const { kept } = scan(codePoints(src));
    let out = '', k = 0;
    for (const ch of src) {
      out += kept[k] || ch === '\n' ? ch : ' '.repeat(ch.length);
      k++;
    }
    return out;
  }

  /**
   * @param {string} source the user's module
   * @returns {{ line: number, column: number, message: string }[]} empty when the module is allowed
   */
  function check(source) {
    const cp = codePoints(source);
    const cpp = findCPP(cp);
    const found = cpp >= 0
      ? [{ at: cpp, message: '`{-# LANGUAGE CPP #-}` is not allowed in the playground, because it runs a program outside it' }]
      : scan(cp).found;
    const position = positions(cp);
    return found
      .map((f) => ({ ...position(f.at), message: f.message }))
      .sort((a, b) => a.line - b.line || a.column - b.column);
  }

  const api = { check, blank, ALLOWED };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.P101Guard = api;
})(typeof self !== 'undefined' ? self : globalThis);
