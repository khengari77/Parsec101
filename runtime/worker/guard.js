// Refuses user modules that could reach stdin, the FFI or the runtime's
// files, before compiling.
//
// User code shares stdin with the REPL: code that read stdin would swallow
// the REPL's next command (#18). A parser of type `Parsec String () a` is
// pure, so it can only reach stdin through unsafePerformIO and friends,
// which the build plan rejects for safety anyway. This is a filter against
// accidents and shared links, not a sandbox: the sandbox is the worker
// itself, which has no DOM, and the CSP (Phase 5).
//
// The check looks at the module with comments, strings and character
// literals blanked out (newlines kept, so positions stay right), so the
// words in a comment or a string don't trip it.
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  const WHY = 'is not allowed in the playground, because it could read input the runtime needs';
  // Each rule: what to find, the message ($1 is the first group), and
  // whether the position is that of the group (the module name of an
  // import) rather than of the match.
  /** @type {[RegExp, string, boolean][]} */
  const RULES = [
    [/\bforeign\s+import\b/g, '`foreign import` ' + WHY, false],
    // `_primitive` is MicroHs's keyword for a runtime primitive, and
    // `_primitive "IO.performIO"` is unsafePerformIO under another name.
    [/(?<![\w'])(_primitive)\b/g, '`$1` ' + WHY, false],
    [/\b(unsafePerformIO|unsafeDupablePerformIO|unsafeInterleaveIO|unsafeDupableInterleaveIO|unsafeIOToST|unsafeIOToSTM|unsafeFixIO|unsafeLocalState|primPerformIO|accursedUnutterablePerformIO)\b/g, '`$1` ' + WHY, false],
    // An import starts a line or follows `{` or `;` (explicit layout).
    // Primitives and Mhs.* are MicroHs's internals; any module named
    // *.Unsafe exports escapes from IO or ST.
    [/(?:^|[{;])[ \t]*import\s+(?:qualified\s+)?(System\.IO\.Unsafe|GHC\.IO(?:\.[A-Z][\w.]*)?|Foreign(?:\.[A-Z][\w.]*)?|Primitives|Mhs(?:\.[A-Z][\w.]*)?|(?:[A-Z]\w*\.)+Unsafe)(?![\w.])/gm, 'importing `$1` ' + WHY, true],
  ];

  const SYMBOL = new Set('!#$%&*+./<=>?@\\^|-~:');
  /** @param {string | undefined} c */
  const isIdent = (c) => c !== undefined && /[\w']/.test(c);

  /**
   * The source with comments, string literals and character literals
   * replaced by spaces, keeping newlines.
   * @param {string} src
   */
  function blank(src) {
    const out = src.split('');
    /** @param {number} i */
    const clear = (i) => { if (out[i] !== '\n') out[i] = ' '; };
    let i = 0;
    const n = src.length;
    while (i < n) {
      const c = src[i];
      if (c === '{' && src[i + 1] === '-') {
        // Nested block comment (pragmas too).
        let depth = 0;
        while (i < n) {
          if (src[i] === '{' && src[i + 1] === '-') { depth++; clear(i); clear(i + 1); i += 2; }
          else if (src[i] === '-' && src[i + 1] === '}') { depth--; clear(i); clear(i + 1); i += 2; if (depth === 0) break; }
          else { clear(i); i++; }
        }
      } else if (c === '-' && src[i + 1] === '-' && !SYMBOL.has(src[i - 1] ?? ' ')) {
        // A line comment is two or more dashes not followed by a symbol
        // character; otherwise (`-->`) it is an operator.
        let j = i;
        while (src[j] === '-') j++;
        if (j < n && SYMBOL.has(src[j])) { i = j; continue; }
        while (i < n && src[i] !== '\n') { clear(i); i++; }
      } else if (c === '"') {
        clear(i); i++;
        while (i < n && src[i] !== '"' && src[i] !== '\n') {
          if (src[i] === '\\') {
            clear(i); i++;
            if (i < n && /\s/.test(src[i])) {
              // A string gap: backslash, white space, backslash.
              while (i < n && src[i] !== '\\') { clear(i); i++; }
            }
          }
          if (i < n) { clear(i); i++; }
        }
        if (i < n && src[i] === '"') { clear(i); i++; }
      } else if (c === "'" && !isIdent(src[i - 1])) {
        // A character literal, unless the quote is a prime (foo').
        const m = /^'(?:\\[^']*|[^'\\\n])'/u.exec(src.slice(i, i + 16));
        if (m) { for (let k = 0; k < m[0].length; k++) clear(i + k); i += m[0].length; } else i++;
      } else {
        i++;
      }
    }
    return out.join('');
  }

  /**
   * @param {string} source the user's module
   * @returns {{ line: number, column: number, message: string }[]} empty when the module is allowed
   */
  function check(source) {
    const text = blank(source);
    const found = [];
    for (const [re, message, atName] of RULES) {
      re.lastIndex = 0;
      let m;
      while ((m = re.exec(text)) !== null) {
        const at = atName ? m.index + m[0].lastIndexOf(m[1]) : m.index;
        const before = text.slice(0, at);
        const line = before.split('\n').length;
        const column = at - before.lastIndexOf('\n');
        found.push({ line, column, message: message.replace('$1', m[1] ?? '') });
      }
    }
    return found.sort((a, b) => a.line - b.line || a.column - b.column);
  }

  const api = { check, blank };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.P101Guard = api;
})(typeof self !== 'undefined' ? self : globalThis);
