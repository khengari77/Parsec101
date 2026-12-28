# Parsec playground — build plan

Dec 19, 2026 · @Abdulrahman

## Summary

Build a static web app where users paste ordinary `Text.Parsec` code and a set of test strings, then see for each string what matched, a tree of named spans, and why a failure happened. As on regex101, everything runs in the browser: MicroHs, compiled to WebAssembly, compiles and runs the user’s Haskell inside a Web Worker against a traced fork of parsec. The UI is Rust (Leptos) compiled to WebAssembly.

**Goals for v1**

- Standard parsec code runs unchanged: users import `Text.Parsec`, write `parser :: Parsec String () a`, and nothing else.
- Results update shortly after each edit, with no server round trip.
- Several test strings at once, each marked parsed or failed, with spans highlighted like capture groups. Span names come from the labels users already write with `<?>`.
- A failure view: the furthest position reached, what was expected there, which alternatives were tried, and where `try` or a consuming branch stopped backtracking.
- Shareable permalinks with no backend.

**Out of scope for v1**

- megaparsec, attoparsec and other libraries.
- GHC-only extensions that MicroHs lacks, Template Haskell, IO in user code.
- Accounts, a saved-pattern library, server-side storage.

## Architecture

The app is static files; no server ever runs user code. The main thread owns the UI and editors, and a single Web Worker owns the MicroHs WebAssembly instance that compiles and runs the parser.

*Diagram: User code runs only inside a worker in the browser (architecture · main thread and worker)*

On each edit, the worker client sends the source and examples to the worker. The driver compiles the user’s module against the embedded packages, runs the harness on every example, and returns one JSON trace that the UI renders.

## Tracing engine: parsec-traced

The core is a fork of [haskell/parsec](https://github.com/haskell/parsec) that keeps the exported API and module names (`Text.Parsec`, `Text.ParserCombinators.Parsec`) and records a trace as a side effect of running. Users’ imports and type signatures stay exactly as they are.

**Changes inside the fork** (all hidden; nothing exported changes)

1. **A character offset in `State`.** parsec tracks only `SourcePos` (line, column); highlighting needs offsets. Increment it wherever input is consumed (`tokenPrim`, `tokens`).
2. **A committed-span log as a hidden field of `State`.** On success, `label` and `<?>` push `(name, start, end, depth)`. parsec starts each alternative from the state saved before the failed branch, so spans from abandoned branches disappear with no extra code.
3. **An attempt log threaded through all four `ParsecT` continuations** (consumed-ok, consumed-error, empty-ok, empty-error). It travels forward along every path and is never restored from a saved state, so backtracking cannot remove entries. It records every labelled attempt and how it ended.

The attempt log does not go in the underlying monad (`ParsecT s u (State Log)`). That would change the type users write, and explicit `ParsecT s u Identity` signatures would stop compiling.

**Attempt-log events**

| Event | Recorded when | Shown as |
| --- | --- | --- |
| enter | a labelled parser starts | nesting in the trace timeline |
| ok | it succeeds | a span in the trace, marked consumed or empty |
| fail-empty | it fails without consuming | an alternative tried at that offset |
| fail-consumed | it fails after consuming | the point where a branch committed |
| rewind | `try` turns a consumed failure into an empty one | where `try` allowed backtracking |
| commit | the choice operator skips its right side because the left side failed after consuming | the classic “why was my alternative never tried” case |

Each event carries the label, start offset, end or furthest offset, and depth.

**Granularity and limits**

- Labels only by default. An option adds token-level events (each `satisfy`) for debugging lexers.
- A configurable event cap per example, with a `truncated` flag when it is hit.
- The result is rendered with `show` and cut to a configurable length.
- Offsets count Unicode code points (Haskell `Char`). The UI converts them to the UTF-16 indices the editor uses.

**Harness**

We ship `Harness.hs`; it imports the user’s module and prints one JSON document:

```haskell
module Harness (main) where

import Text.Parsec.Trace.Run (runExamples)
import UserParser (parser)

main :: IO ()
main = runExamples parser  -- reads the examples, prints the JSON trace
```

`runExamples` (in parsec-traced) needs `Show a` for the result. It reads its input from files in `ex/`:

- `n` and `0` … `n-1`: the examples, as UTF-8;
- `limit`: the cut for `value`, 200 by default, 0 for none;
- `cap`: the trace's cap on events and spans, 2000 by default;
- `tokens`: `1` adds token-level events;
- `nonce`: the marker suffix. The harness empties this file once it has read it, before the parser runs, so user code that gets IO can't read it.

An empty `limit`, `cap` or `tokens` file means the default.

It prints the document on one line, between `@@BEGIN<nonce>@@` and `@@END<nonce>@@`. A hand-written JSON encoder avoids depending on aeson.

## Trace contract (JSON, version 1)

One JSON document per run is the only interface between the Haskell engine and the Rust UI. It is versioned, so either side can change behind it. Rust decodes it with serde; golden files pin its shape.

Version 1 changed shape before the first deploy (`children` became `depth`, `status` gained `exception`) and kept its number: it was never released, and the UI, worker and harness deploy together behind hashed URLs. The first change to the shape after the first deploy makes it 2.

A successful example:

```json
{
  "version": 1,
  "phase": "run",
  "examples": [
    {
      "input": "2026-12-19",
      "status": "ok",
      "value": "Date 2026 12 19",
      "consumed": 10,
      "spans": [
        { "name": "date",  "start": 0, "end": 10, "depth": 0 },
        { "name": "year",  "start": 0, "end": 4,  "depth": 1 },
        { "name": "month", "start": 5, "end": 7,  "depth": 1 },
        { "name": "day",   "start": 8, "end": 10, "depth": 1 }
      ],
      "attempts": [
        { "ev": "enter", "label": "date", "at": 0, "depth": 0 },
        { "ev": "ok", "label": "year", "at": 0, "end": 4, "depth": 1 }
      ],
      "error": null,
      "truncated": false
    }
  ]
}
```

A failed example has `"status": "fail"`, `"value": null` and an error object. `messages` holds the texts given to `fail`:

```json
"error": {
  "offset": 5, "line": 1, "column": 6,
  "unexpected": ["\"/\""],
  "expected": ["digit"],
  "messages": [],
  "rendered": "(line 1, column 6):\nunexpected \"/\"\nexpecting digit"
}
```

An example whose parse or value throws (`error`, `undefined`, a `many` of a parser that accepts nothing) has `"status": "exception"`, `"value": null`, `"error": null` and the exception's text in `exception`, a key that only such an example has. The other examples are as if nothing threw. If only the value's `show` threw, the trace is kept; if the parse itself threw, `consumed` is 0 and `spans` and `attempts` are empty:

```json
{ "input": "!", "status": "exception", "value": null, "consumed": 0, "spans": [], "attempts": [],
  "error": null, "exception": "bang", "truncated": false }
```

**Rules**

- Offsets are code points from the start of the input; `end` is exclusive.
- `line` and `column` are parsec's own, from 1, and can be 0 or negative: a parser can set any position with `setPosition`. Offsets are counted by the harness and never negative.
- Spans nest by containment; siblings are in input order. They come as one flat list in document order (a span before the spans inside it), each with its `depth` (0 at the top); a span's parent is the nearest span before it with a smaller depth. The list is flat, not nested, so no reader recurses however deep the parse went. Only committed spans appear: those on the path the parse finally took. A failed parse has none.
- `attempts` lists every event in order, backtracked ones included. `ev` is one of these:
  - `enter`;
  - `ok`, `fail-empty` or `fail-consumed`;
  - `rewind`, when `try` turns a consuming failure into an empty one;
  - `commit`, when `<|>` skips its right side because the left side consumed.
- Every event but `enter` carries `end`: where the parser stopped for `ok`, and the parse error's offset for the others.
- Labels nest. A label's `enter` and its `ok` or failure share a `depth`, the number of labels around it. `rewind` and `commit` are labelled with the innermost label around the `try` or `<|>` ("" at top level).
- Token-level events carry `"token": true`, and the key is absent otherwise. They have no `enter`, and their label is the token.
- `truncated` means the cap was reached: `attempts` is then the run's first events. A label's spans are recorded as it ends, so the span cap drops outer spans first.
- These rules assume a parser that moves only forwards. `setParserState`, `setInput` and `setPosition` can break the ordering and the nesting.
- `runExamples` takes a `Parsec String () a`: `String` input, no user state.
- `value` is the `show` output, truncated.
- `exception` is cut to 2000 code points. For `error "..."` it is the message alone, the same under GHC and MicroHs; for other exceptions it is `displayException`, which can differ between the two. Only an asynchronous exception (the interrupt that cancels a run) still stops the document midway, so the line has no END marker.
- Strings are UTF-8, with non-ASCII written raw. `@` is escaped as `\u0040`, so no string can contain a marker. A surrogate code point, which UTF-8 cannot carry, becomes U+FFFD.
- `rendered` is parsec’s own error text, so users see the message the library itself produces.
- `"phase": "compile"` replaces `examples` with `diagnostics`: a list of `{ line, column, message }` from MicroHs.
- Timeouts and worker crashes are reported by the worker client, not the engine, as `"phase": "timeout"` or `"phase": "crash"`.

The Rust types in `crates/trace-contract` define the `run` document. Their structs refuse unknown fields and any version but 1. `parsec-traced/golden/*.json` are the documents GHC prints for the spike grammars and four golden-only grammars:

- `choice` covers every event kind, for labels and for tokens, and a `fail` message.
- `unicode` covers non-ASCII input and labels, and a surrogate in a label.
- `capped` covers the cap.
- `throws` covers exceptions: one in the parse, which loses the trace, and one in `show`, which keeps it.

`ci/golden.sh` rewrites the golden files, and `ci/golden.sh --check` fails on any difference. The contract crate's tests decode every golden file and check the rules above. The MicroHs job's session test checks that the browser build prints the same text for the golden-only grammars, decoded from UTF-8.

## Browser runtime: MicroHs in a worker

MicroHs’s existing browser build shows the approach is viable. Its [web Makefile](https://github.com/augustss/MicroHs/blob/master/web-mhs/Makefile) compiles the whole compiler with emscripten (`mhs -temscripten_web ... --embed-packages base:canvhs`). The repo ships `mhs-embed.wasm` at about 1.9 MB plus a 112 KB JS loader. Its [package list](https://github.com/augustss/MicroHs/blob/master/Makefile.packages), headed “These are the ones I know compile”, includes parsec, transformers and mtl. Its base library includes `Data.Text` and `Data.ByteString`. None of this has been built or timed for this project yet; Phase 0 does that.

**Build**

- Embed base, transformers, mtl and parsec-traced as precompiled packages, so only the user’s module compiles on each edit.
- Replace the web build’s REPL entry point with a driver. It writes `UserParser.hs` and the examples into the in-memory filesystem, compiles them with `Harness.hs`, runs the result, and returns stdout (the JSON).
- Fix a maximum heap size at build time, so a runaway parser hits a limit instead of exhausting the tab.

**Worker protocol**

- Main thread to worker: `{ runId, source, examples, options }`. Worker to main thread: `{ runId, json }` or `{ runId, error }`.
- Edit timing is in `docs/edit-timing.md` (decided after Phase 0): test-string edits run after a 200 ms pause, code edits after 300 ms when the module parses and 1.5 s when it doesn't. One run at a time: a newer state waits for the busy worker instead of killing it, because a replacement worker costs more than the run it would cut short (provisional until issue #18 decides on the spare worker).
- The worker sends `{ type: 'compiled', runId, ok }` as soon as compiling ends, so the UI can show whether the module type-checks before the results arrive.
- A wall-clock timeout per run, adjustable by the user. On timeout, terminate the worker and report `"phase": "timeout"`.
- Keep one spare worker initialised, so a kill does not cost a cold start.
- parsec already raises an error when `many` is applied to a parser that accepts the empty string, so that common loop shows up as an error. Left recursion and other runaway recursion still need the timeout.

**Safety**

User code runs in the user’s own browser, like a pattern on regex101. The real risk is a permalink that runs someone else’s code.

- The worker has no DOM access.
- Serve with a Content Security Policy that limits network requests to the app’s own origin (`connect-src 'self'`).
- In v1, reject source containing `foreign import` or `unsafePerformIO`.

**Caching**

Content-hashed file names with long-lived HTTP caching, plus a service worker, so the app works offline after the first visit.

## Interface

The layout follows regex101: settings on the left, source on top, test strings below, analysis on the right.

| Area | Contents |
| --- | --- |
| Left sidebar | Runtime info (MicroHs and parsec-traced versions), entry name (`parser`), timeout, trace granularity, a quick reference of `Text.Parsec` combinators |
| Source editor | The Haskell module in CodeMirror 6 with Haskell highlighting; MicroHs compile errors as inline lint markers |
| Test strings | One editor per example: spans highlighted like capture groups (colour by depth, name on hover), an ok or fail badge, an optional expectation |
| Match tab (right) | Span tree for the selected example; hover or click highlights the text |
| Trace tab (right) | The attempt log as an indented timeline, filters by label, and a step scrubber that moves a cursor through the input, like regex101’s debugger |
| Error tab (right) | Furthest offset, expected and unexpected, parsec’s rendered message, and the alternatives tried at that offset with commit and rewind markers |
| Unit tests (bottom) | Per example: should parse, should fail, or should produce a given `show` value; a pass count |

**Stack**

- Rust with Leptos in client-side rendering mode, built with trunk.
- CodeMirror 6 through a small JS module bound with wasm-bindgen. Pure-Rust editors are not mature enough for highlighting and lint markers.
- The worker client in Rust through web-sys. The worker itself is the emscripten JS loader plus the driver.
- Permalinks: source, examples and options compressed and base64url-encoded in the URL fragment, so nothing is sent to a server. A link's CR and CRLF become newlines when it is read, as the editors make them, so a test string's marks and `consumed` count the characters the editor shows. A test string can't hold a CR; `endOfLine` and `crlf` still work inside the parser's own `parse` calls.
- Hosting on any static host, such as GitHub Pages.

## Roadmap

Six phases, each closed by an exit gate. Phase 0 is the decision point: if MicroHs cannot build parsec or compiles too slowly, switch the runtime to GHC in the browser before writing UI code.

*Diagram: Phase 0 decides whether to build on MicroHs (roadmap · 6 phases, each with an exit gate)*

Phases 1 and 2 touch no UI, so the engine and runtime are proven with native and headless tests before any interface work. Phase 0 is done: MicroHs stays, in the fallback zone of the latency budget. The current phases, gates and order of work are in `docs/roadmap.md`.

## Testing

A wrong trace is worse than a plain UI bug, so most tests sit at the engine.

- **Fork against upstream.** Run parsec’s own test suite against parsec-traced under GHC. It uses tasty, which is not known to build under MicroHs (untested), so the fork’s MicroHs build is checked separately, with the GHC-against-MicroHs tests below. Under GHC, QuickCheck properties check that parse results and rendered errors match upstream parsec on random inputs for a set of sample grammars.
- **Trace invariants.** Committed spans nest properly, lie inside the consumed input, and each has a matching `ok` event in the attempt log.
- **GHC against MicroHs.** Run the same harness natively under GHC and under MicroHs on a corpus of grammars and inputs; the JSON must be identical. This catches MicroHs semantic differences early.
- **Contract.** Every golden file decodes with the Rust serde types.
- **Browser.** Playwright end-to-end tests for paste-and-run, highlighting, timeout recovery, worker restart and permalink round trips, in Chrome, Firefox and Safari.
- **Performance budget.** CI records cold-load size and time, compile time per edit, and run time on a large input, so regressions show up.

## Risks and open questions

The largest unknown is how long MicroHs takes to compile a user module in the browser; everything else has a known mitigation.

| Risk | Effect | Mitigation |
| --- | --- | --- |
| MicroHs compiles each edit too slowly | No live feedback | Measure in Phase 0. Fallbacks: run on an explicit button, or GHC in the browser (a \~50 MB download, interpreted bytecode) |
| MicroHs differs from GHC (extensions, defaulting, error text) | Code that works in GHCi fails here | Document the supported subset, show MicroHs errors verbatim, golden tests against GHC |
| The fork drifts from upstream parsec | Ongoing maintenance | Keep the patch small and confined to a few modules; rebase on each parsec release |
| Large inputs produce huge traces | Slow UI, high memory | Event cap, truncation flag, virtualised trace list |
| Code-point and UTF-16 offsets disagree | Highlights drift on emoji and other non-BMP text | Convert in one place in the UI; test with emoji and Arabic |
| Permalinks run other people’s code | Abuse | No DOM in the worker, CSP, reject FFI and `unsafePerformIO` |

**Open questions**

- Project name.
- UI in Rust (Leptos) as planned, or all-Haskell with Miso through jsaddle-wasm, leaving a single language.
- Whether v1 supports `Text` and `ByteString` streams or `String` only.
- The licences of parsec and MicroHs for redistributing both inside the bundle.

## Sources

- [MicroHs repository](https://github.com/augustss/MicroHs): [Makefile.packages](https://github.com/augustss/MicroHs/blob/master/Makefile.packages) and [web-mhs/Makefile](https://github.com/augustss/MicroHs/blob/master/web-mhs/Makefile), read at commit b71de37 (2026-12-19)
- [MicroHs in the browser](https://discourse.haskell.org/t/microhs-in-the-browser/14055), Haskell Discourse
- [GHC now runs in your browser](https://discourse.haskell.org/t/ghc-now-runs-in-your-browser/13169), Haskell Discourse
- [haskell/parsec](https://github.com/haskell/parsec)
