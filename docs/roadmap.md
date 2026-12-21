# Roadmap

Six phases, each closed by an exit gate. Progress is tracked in issue #21. Revised on 2026-12-20, after Phase 1's engine and Phase 2's runtime were built; what changed and why is at the end.

## Phases

| Phase | Goal | Exit gate | Status |
| --- | --- | --- | --- |
| 0. Feasibility spike | MicroHs and parsec running in a browser worker, timed | The latency budget below is met, or a fallback is chosen | Done (#13): fallback zone, MicroHs stays |
| 1. parsec-traced engine | The fork, the harness and the JSON trace v1 | parsec's tasty suite passes on the fork under GHC; the fork builds under MicroHs; trace invariants hold; golden files for a grammar corpus decode with the Rust types; the trace's cost is measured in the browser build | Built (#23, #25, #26). Left: the cost write-up and the #17 reports |
| 2. Browser runtime | Worker on a versioned protocol, timeouts, cancel, heap and spare policy, worker client in Rust | Headless Chrome and Firefox give the same JSON as native GHC on the corpus, apart from the differences documented under #17 | Done (#24): the gate passes in Chrome and Firefox in CI |
| 3. UI MVP | Leptos shell, CodeMirror source and test-string editors, the edit timing wired in, span highlights, badges | Paste-and-run works end to end in Chrome and Firefox; the edit waits are tuned on a laptop | Edit timing crates done (#16). A first full build, the 24-hour MVP, is on the `ui-mvp` branch: editors, badges, highlights and the worker, end to end. Left: Firefox, the laptop tuning, review |
| 4. Trace and error views | Match tab, Trace timeline with scrubber, Error tab with commit/rewind markers, unit-test row | Views agree with the trace on the corpus; emoji and Arabic highlight correctly | Started on `ui-mvp`: match tree, error panel, a step debugger, explanation and unit-test rows, all from the trace v1. Not yet checked against the gate |
| 5. Release | Permalinks, CSP, FFI/`unsafePerformIO` rejection, service worker, third-party notices, static host, latency in CI | Public deploy, offline after first visit, CI records size and latency | Size budgets already in CI |

## Order of work

1. **Close Phase 1**: the trace's cost in `docs/phase1-results.md`, what the browser build supports in `docs/supported-subset.md`, and the remaining MicroHs reports (#17).
2. **Phase 3 and a first cut of Phase 4, as one MVP** (branch `ui-mvp`), built in parallel for a demo instead of the thin slice this list first planned. It runs the whole path end to end, so the thin slice is no longer needed. Next: review it, merge it, then check it against both gates: Firefox, the laptop waits, and the corpus agreement for the views.
3. **Speed, alongside**, in MicroHs upstream, where two fixes have already landed (#629, #631). Speed is the main product risk now: a code edit of the JSON grammar still takes about 1.2 s, the REPL gets about 14 ms slower with every compile (the runtime replaces the worker after 20), and with the trace at its default cap a warm edit of the expression grammar takes about 2 s in CI's Chrome. On a laptop held at 0.9 GHz by power saving, a warm JSON run takes 2.4 s in Node and about 4 s in the UI. The per-compile slowdown comes first, then #15.

## Phase 1: what the gate checks

- **parsec's own tests.** parsec's suite uses tasty, which is not known to build under MicroHs, so it runs on the fork under GHC in CI's Haskell job (#8). The fork's MicroHs build is checked by the QuickCheck comparison of the browser build with GHC.
- **Trace invariants.** Committed spans nest, lie inside the consumed input, and each has a matching `ok` event, as QuickCheck properties (#25).
- **Golden files.** A trace for each grammar in the corpus, decoded by the Rust types in `crates/trace-contract` (#26).
- **Trace cost.** Measured on the browser build: the default cap is 2000 events, set from those numbers. The write-up is the last Phase 1 item.
- **Differences from GHC** (#17). `Double` conversion is correctly rounded since MicroHs 0.18.3.0 (#27). `Int` stays 32 bits in the browser, as on GHC's own wasm32 backend, and the playground says so.

## Phase 2: what PR #24 added

The worker owns one MicroHs instance and speaks protocol v1 (`docs/runtime-protocol.md`); the Rust worker client (`crates/worker-client`) handles the queue, timeouts, cancelling, crashes, recycling and the heap. Two runtime findings shaped it: a Ctrl-C outside an evaluation ends MicroHs's REPL, so cancels are sent only while the harness runs; and every compile makes later edits slower, so an idle worker is replaced after 20 compiles. Results in `docs/phase2-results.md`. Still open from it: laptop and Safari numbers, the `Integer` recursion depth (#17), and whether 20 compiles is the best recycle point.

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

Phase 0 measured on a cloud VM, not a laptop, and only in Chrome. Firefox, Safari and a laptop are still to measure: in CI for Phase 2's gate, and on a laptop when the waits are tuned (#14).

## Open decisions

| Question | Status |
| --- | --- |
| Project name | Decided: Parsec101. |
| UI: Rust/Leptos or Haskell/Miso | Decided: Leptos in client-side mode, built with trunk, as one static bundle with no server. CI enforces the no-server rule (`docs/ci.md`). |
| Streams in v1 | Decided: `String` only. `ByteString` offsets would be bytes rather than code points, which complicates the trace contract. The fork counts offsets stream-generically so `Text` can follow. |
| Licences | Decided: this repo is `MIT OR Apache-2.0`; `parsec-traced/` stays BSD-2-Clause. The app bundles MicroHs (Apache-2.0), parsec (BSD-2-Clause) and tree-sitter (MIT), and ships their notices. |
| What the playground promises about `Int` and `Double` | Decided: `Double` matches GHC (MicroHs 0.18.3.0); `Int` is 32 bits, as on GHC's wasm32 backend. |
| Heap size and spare worker | Decided (PR #24): a 32M-cell heap, about 450 MB, and no spare worker. One setting each. |
| Kill a superseded run, or wait for it | Decided (PR #24): soft cancel, Ctrl-C and then terminate if it isn't answered within 3 s. |
| Edit waits as user settings | Open (#14). The scheduler already supports changing them at run time. |
| Static host | Open, needed by Phase 5. GitHub Pages serves private repositories only on paid GitHub plans, so on the current plan the repository would be public by release, or the app would go on another static host. |

## What changed on 2026-12-20 (second revision)

- **Phase 1 built**: the fork (#23), the trace inside it (#25), `Trace.Run`, the trace v1 and its Rust contract (#26), and the MicroHs bump that fixed `Double` (#27).
- **Phase 2 built** in PR #24, alongside Phase 1, as the first revision allowed.
- **`Int` and `Double` decided**, and the heap, spare and cancel decisions taken as PR #24 recommended.
- **Order of work** now puts a thin end-to-end slice before the rest of the UI, and names speed as the main risk, worked on in MicroHs upstream.
- **Later the same day:** PR #24 merged, so Phase 2 is done. The UI was then built as a 24-hour MVP on `ui-mvp` (Phase 3 and a first cut of Phase 4) in place of the thin slice.

The first revision, earlier the same day, closed Phase 0, let Phases 1 and 2 run in parallel, moved edit timing out of Phase 3, and added the Phase 1 cost and `Int`/`Double` items, headless Firefox in Phase 2's gate, laptop tuning in Phase 3's, and the notices and host to Phase 5.
