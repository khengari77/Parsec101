# Roadmap

Six phases, each closed by an exit gate. Progress is tracked in issue #21. Revised on 2026-12-20 and 21, after Phase 1's engine and Phase 2's runtime were built, with the statuses brought up to date on 2026-12-28; what changed is at the end.

Terms: the *corpus* is the test grammars in `spike/grammars` (date, JSON, expression and others) and the golden-only ones in `parsec-traced/golden`. The *harness* is the Haskell module that runs the user's parser and prints the trace JSON. A *spare* would be a second worker booted in advance. *Recycling* replaces a worker with a fresh one.

## Phases

| Phase | Goal | Exit gate | Status |
| --- | --- | --- | --- |
| 0. Feasibility spike | MicroHs and parsec running in a browser worker, timed | The latency budget below is met, or a fallback is chosen | Done (#13): fallback zone, MicroHs stays |
| 1. parsec-traced engine | The fork, the harness and the JSON trace v1 | parsec's tasty suite passes on the fork under GHC; the fork builds under MicroHs; trace invariants hold; golden files for a grammar corpus decode with the Rust types; the trace's cost is measured in the browser build | Built (#23, #25, #26, #27). Left: the cost write-up, `docs/supported-subset.md` and the #17 reports |
| 2. Browser runtime | Worker on a versioned protocol, timeouts, cancel, heap and spare policy, worker client in Rust | Headless Chrome and Firefox give the same JSON as native GHC for the date, JSON and expression grammars, apart from the differences documented under #17 | Done (#24, #29). The gate passes in Chrome and Firefox in CI. After #24 merged, a slow runner timed Firefox's first expression run out at 3 s. Since #29 the corpus checks only guard against hangs and record their times, and the gate warns past the runtime's 5 s default |
| 3. UI MVP | Leptos shell, CodeMirror source and test-string editors, the edit timing wired in, span highlights, badges | Paste-and-run works end to end in Chrome and Firefox; the edit waits are tuned on a laptop | Built (#16, #30), then fixed and sped up (#37, #38): editors, badges, span highlights, the edit timing with the parse check, saved drafts and the real worker, end to end in Chrome, with Chrome tests in CI. Named grammars kept in the browser came with #40. Left: Firefox, and tuning the edit waits on a laptop (#14) |
| 4. Trace and error views | Match tab, Trace timeline with scrubber, Error tab with commit/rewind markers, unit-test row | Views agree with the trace on the corpus; emoji and Arabic highlight correctly | First cut in #30: a match tree, an Error panel, a step-through trace view, an explanation in sentences and unit-test rows, all from the trace v1. Not yet checked against the gate |
| 5. Release | Permalinks, CSP, FFI/`unsafePerformIO` rejection, service worker, third-party notices, static host, latency in CI | Public deploy, offline after first visit, CI records size and latency | Permalinks (#30), the source guard (#24, #37), the third-party notices (#37) and the size budgets are done, and the site is on Cloudflare. Left: CSP, the service worker and latency in CI |

## Order of work

1. **Close Phase 1**: write `docs/phase1-results.md` with the trace's cost in the browser build (a gate item), and `docs/supported-subset.md` with what the browser build supports. Send the remaining MicroHs reports (#17). Those last two are not gate items.
2. **Phase 3 and a first cut of Phase 4** are built (#30, #37, #38, #40). Next: check them against both gates: Firefox, the laptop waits (#14), and the views against the trace on the corpus.
3. **Speed, alongside**, worked on in MicroHs upstream. Speed is the main product risk.
   - A code edit of the JSON grammar still takes about 1.2 s.
   - The REPL gets about 14 ms slower with every compile, so the runtime replaces the worker after 20.
   - In CI's Firefox, the expression grammar's first run takes 2 to 3.2 s (`corpusFirstRunMs` in the gate's results, #29).
   - The trace at its default cap adds about 20 to 35% to a warm code edit in Chrome. These are local numbers, to go into that write-up.
   - On a laptop throttled to 0.9 GHz by power saving, a worst case rather than the budget's mid-range laptop, a JSON run that doesn't recompile took 2.4 s in Node and about 4 s in the MVP in Chrome (measured 2026-12-21). #38 has since cut a run after a test-string edit on one laptop from 3.2 s to 0.2 s, by its own numbers.

   The per-compile slowdown comes first, then #15. The two upstream fixes so far, augustss/MicroHs#629 and #631, were correctness fixes for #17, not speed.

## Phase 1: what the gate checks

- **parsec's own tests.** parsec's suite uses tasty, which is not known to build under MicroHs, so it runs on the fork under GHC in CI's Haskell job (#8). The fork's MicroHs build is checked by the QuickCheck comparison of the browser build with GHC.
- **Trace invariants.** Committed spans nest, lie inside the consumed input, and each has a matching `ok` event, as QuickCheck properties (#25).
- **Golden files.** A trace for each grammar in the corpus, decoded by the Rust types in `crates/trace-contract` (#26).
- **Trace cost.** The default cap is 2000 events (#26), set from native MicroHs numbers. A 1 KB expression input gives 227 KB of JSON and a 3.6 s run at that cap, against 716 KB and 9.9 s at the old cap of 10000. The browser build's numbers and their write-up are the last Phase 1 item.
- **Differences from GHC** (#17). `Double` conversion is correctly rounded since MicroHs 0.18.3.0 (#27). `Int` stays 32 bits in the browser, as on GHC's own wasm32 backend. The app doesn't say so yet.

## Phase 2: what PR #24 added

The worker owns one MicroHs instance and speaks protocol v1 (`docs/runtime-protocol.md`); the Rust worker client (`crates/worker-client`) handles the queue, timeouts, cancelling, crashes, recycling and the heap. Two runtime findings shaped it: a Ctrl-C outside an evaluation ends MicroHs's REPL, so cancels are sent only while the harness runs; and every compile makes later edits slower, so an idle worker is replaced after 20 compiles. The results are in `docs/phase2-results.md`. None of these is part of the gate. Still open from it: laptop and Safari numbers, the `Integer` recursion depth (#17), and whether 20 compiles is the best recycle point.

## Phase 0: result

Phase 0 ran on 2026-12-19 (issues #1 to #7, PR #13); the numbers are in `docs/phase0-results.md`. A warm code edit of the JSON grammar took 1.2 to 1.6 s median in Chrome, so MicroHs landed in the fallback zone of the budget below: it stays, but runs don't follow every keystroke. The download (2.44 MB brotli) and cold start are inside the go limits. A test-string edit, which doesn't recompile, took 0.34 to 0.65 s.

The answer to the fallback is the edit timing in `docs/edit-timing.md` (PR #16): 200 ms after a test-string edit, 300 ms after a code edit that parses, 1.5 s after one that doesn't, one run at a time, and the last results kept on screen, dimmed, while a new run is in flight. Making code edits themselves faster is #15.

### Latency budget

Measured on a mid-range laptop in Chrome, for the medium (JSON) grammar with five short examples:

| Measure | Go | Fallback zone | No-go |
| --- | --- | --- | --- |
| Warm edit to JSON result (compile + run), median | ≤ 500 ms | 0.5 to 2 s | > 2 s |
| Same, 95th percentile | ≤ 1 s | ≤ 3 s | > 3 s |
| Cold start to first result, broadband | ≤ 3 s | ≤ 8 s | > 8 s |
| Download, brotli | ≤ 4 MB | ≤ 8 MB | > 8 MB |

Phase 0 measured on a cloud VM, not a laptop, and only in Chrome. Phase 2's gate added Firefox, in CI only. Safari and a mid-range laptop are still to measure; the laptop comes when the waits are tuned (#14).

## Open decisions

| Question | Status |
| --- | --- |
| Project name | Decided: Parsec101. |
| UI: Rust/Leptos or Haskell/Miso | Decided: Leptos in client-side mode, built with trunk, as one static bundle with no server. CI enforces the no-server rule (`docs/ci.md`). |
| Streams in v1 | Decided: `String` only. `ByteString` offsets would be bytes rather than code points, which complicates the trace contract. The fork counts offsets stream-generically so `Text` can follow. |
| Licences | Decided: this repo is `MIT OR Apache-2.0`; `parsec-traced/` stays BSD-2-Clause. The app bundles MicroHs (Apache-2.0), parsec (BSD-2-Clause) and tree-sitter (MIT), among others, and ships their notices as `THIRD_PARTY_NOTICES.txt` (#37). |
| What the playground promises about `Int` and `Double` | Decided: `Double` conversion is correctly rounded, as in GHC (MicroHs 0.18.3.0, #27); `Int` is 32 bits, as on GHC's wasm32 backend. |
| Heap size and spare worker | Decided (PR #24): a 32M-cell heap, about 450 MiB, and no spare worker. Each is one setting in the worker client, so either can change later. |
| Kill a superseded run, or wait for it | Decided (PR #24): soft cancel, Ctrl-C and then terminate if it isn't answered within 3 s. |
| Edit waits as user settings | Open (#14). The scheduler already supports changing them at run time. |
| Static host | Decided: Cloudflare, as static files with no script. |

## What changed on 2026-12-20 and 21

- **Phase 1 built**: the fork (#23), the trace inside it (#25), `Trace.Run`, the trace v1 and its Rust contract (#26), and the MicroHs bump that fixed `Double` (#27).
- **Phase 2 built and merged** (#24), alongside Phase 1. Its Firefox gate flaked on `main` and was fixed in #29.
- **`Int` and `Double` decided**, and the heap, spare and cancel decisions taken as PR #24 recommended.
- **Order of work**: Phase 3 and a first cut of Phase 4 are built as one MVP. Speed is named as the main risk, worked on in MicroHs upstream.

This revision also folds in PR #22, which is superseded and not merged. That PR closed Phase 0, let Phases 1 and 2 run in parallel, moved edit timing out of Phase 3, and added the Phase 1 cost and `Int`/`Double` items, headless Firefox in Phase 2's gate, laptop tuning in Phase 3's, and the notices and host to Phase 5.
