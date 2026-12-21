// Turns what the MicroHs REPL prints after `import Harness` into a verdict
// (did the module compile?) and diagnostics `{ line, column, message }`.
//
// MicroHs at the pinned commit prints every MhsError through formatMhsError
// (src/MicroHs/Error.hs) as `<file>:<line>:<col>: error: <message>`, with
// `./` before the file, and any following lines indented or as plain text
// (`found:`, `expected:`, the search path of a missing module). Errors
// without a location are `mhs: error: <message>`, and any other exception
// `*** Exception: <message>` (src/MicroHs/Interactive.hs, err). Examples are
// in runtime/test/diagnostics.test.cjs, copied from the real build.
//
// Works in a Web Worker (importScripts) and in Node (require).
/* global module */
(function (root) {
  'use strict';

  // eslint-disable-next-line no-control-regex -- the escape of a colour code
  const ANSI = /\x1b\[[0-9;]*m/g;
  // A line that means the compile failed (as the spike's MhsSession).
  const COMPILE_ERROR = /(?:^|: )error: |^\*\*\* Exception: /;
  const LOCATED = /^(?:\.\/)?(.+?):(\d+):(\d+): error: (.*)$/;
  const UNLOCATED = /^(?:mhs: error: |\*\*\* Exception: )(.*)$/;
  const USER_FILE = 'UserParser.hs';

  /**
   * @typedef {{ line: number | null, column: number | null, message: string }} Diagnostic
   */

  /**
   * @param {string[]} output what the REPL printed for `import Harness`
   * @returns {{ ok: boolean, diagnostics: Diagnostic[] }}
   */
  function compileVerdict(output) {
    const lines = output.map((l) => l.replace(ANSI, '')).filter((l) => !l.startsWith('mhs> '));
    if (!lines.some((l) => COMPILE_ERROR.test(l))) return { ok: true, diagnostics: [] };
    /** @type {Diagnostic[]} */
    const diagnostics = [];
    /** @type {Diagnostic | null} */
    let current = null;
    for (const l of lines) {
      const located = LOCATED.exec(l);
      const unlocated = located ? null : UNLOCATED.exec(l);
      if (located) {
        const [, file, line, column, message] = located;
        // An error in another file (the harness, a package) can't be shown
        // at a position in the user's editor: name the file in the message.
        current = file === USER_FILE
          ? { line: Number(line), column: Number(column), message }
          : { line: null, column: null, message: `${file}:${line}:${column}: ${message}` };
        diagnostics.push(current);
      } else if (unlocated) {
        current = { line: null, column: null, message: unlocated[1] };
        diagnostics.push(current);
      } else if (current && !/^loaded /.test(l)) {
        current.message += '\n' + l;
      }
    }
    if (diagnostics.length === 0) diagnostics.push({ line: null, column: null, message: lines.join('\n') });
    return { ok: false, diagnostics };
  }

  const api = { compileVerdict };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.P101Diagnostics = api;
})(typeof self !== 'undefined' ? self : globalThis);
