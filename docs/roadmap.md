# Roadmap

Six phases, each closed by an exit gate. Progress is tracked in issue #21. Revised on 2026-12-20, after Phase 0, edit timing and CI landed on `main`; what changed and why is at the end.

## Phases

| Phase | Goal | Exit gate | Status |
| --- | --- | --- | --- |
| 0. Feasibility spike | MicroHs and parsec running in a browser worker, timed | The latency budget below is met, or a fallback is chosen | Done (#13): fallback zone, MicroHs stays |
| 1. parsec-traced engine | The fork, the harness and the JSON trace v1 | parsec's tasty suite passes on the fork under GHC; the fork builds under MicroHs; trace invariants hold; golden files for a grammar corpus decode with the Rust types; the trace's cost is measured in the browser build | Next. Decisions made (#8), no code yet |
| 2. Browser runtime | Driver, worker protocol (with the early `compiled` message), timeouts, heap and spare policy, worker client in Rust | Headless Chrome and Firefox give the same JSON as native GHC on the corpus, apart from the differences documented under #17 | Parts done in the spike; can start now, in parallel with Phase 1 |
| 3. UI MVP | Leptos shell, CodeMirror source and test-string editors, the edit timing wired in, span highlights, badges | Paste-and-run works end to end in Chrome and Firefox; the edit waits are tuned on a laptop | Edit timing crates done (#16); wiring is #14 |
| 4. Trace and error views | Match tab, Trace timeline with scrubber, Error tab with commit/rewind markers, unit-test row | Views agree with the trace on the corpus; emoji and Arabic highlight correctly | Not started |
| 5. Release | Permalinks, CSP, FFI/`unsafePerformIO` rejection, service worker, third-party notices, static host, latency in CI | Public deploy, offline after first visit, CI records size and latency | Size budgets already in CI |

## Order of work

Phase 1 is the critical path: span highlights (Phase 3) and every Phase 4 view depend on the trace it produces. Phase 2 doesn't. The worker, its protocol, timeouts, the heap and spare policy and the Rust worker client can all be built against today's upstream parsec, which the spike already runs; when the fork lands, only the JSON the harness prints changes. So Phases 1 and 2 run in parallel.

Phase 3 can start once Phase 2 has a worker client, using Phase 1's golden files for the trace. The edit timing it needs is already built and tested (`docs/edit-timing.md`).

## Phase 1: what the gate checks

- **parsec's own tests.** parsec's suite uses tasty, which MicroHs can't build, so it runs on the fork under GHC in CI's Haskell job. The fork's MicroHs build is checked by the QuickCheck comparison of the browser build with GHC, which already runs in CI (decided in #8).
- **Trace invariants.** Committed spans nest, lie inside the consumed input, and each has a matching `ok` event, as QuickCheck properties.
- **Golden files.** A trace for each grammar in the corpus, decoded by the Rust serde types.
- **Trace cost.** The browser build interprets parsec, and recording spans and attempts adds work to every labelled parser. Without tracing, Phase 0 already measured 15 s for a 100 KB input through `Text.Parsec.Expr`. Measure the traced fork against upstream parsec on the Phase 0 benchmark before Phase 2 builds on it, so the event cap and the default granularity are set from numbers.
- **Differences from GHC** (#17). `Int` is 32 bits in the browser, and `Double` conversion isn't correctly rounded. Decide what the playground promises before the golden files are written, because the Phase 2 gate compares against GHC.

## Phase 2: what is already done

From the spike (`spike/web/`, PR #13 and PR #16): the REPL driver, a boot timeout, per-run markers instead of matching `error` in the output, worker replacement after a crash or timeout, and the early `compiled` message. Both reviews of PR #16 confirmed that message on the real wasm build; CI tests it only with a fake REPL.

Left: move the runtime out of `spike/`, the worker client in Rust, a channel for the harness other than stdin, a per-case timeout in the QuickCheck oracle, a type-changing edit in the benchmark (all #18), and the heap and spare decision. Firefox and WebKit can run headless in CI: Playwright downloads them on GitHub's runners, which the Phase 0 environment couldn't.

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
| Streams in v1 | Decided: `String` only. `ByteString` offsets would be bytes rather than code points, which complicates the trace contract. Keep the fork's offset counting stream-generic so `Text` can follow. |
| Licences | Both upstreams are permissive: MicroHs is Apache-2.0, parsec is BSD-2-Clause. Bundling both is fine if their notices ship with the app. parsec-traced must stay BSD-2-Clause. Decided: this repo is `MIT OR Apache-2.0`, the Rust convention. Apache-2.0 gives the patent grant, and MIT gives GPLv2 compatibility and a short text. |
| Heap size and spare worker | Open (#18). `docs/phase0-results.md` recommends 32M cells, about 450 MB per worker: on the slower VM, 24M took 2.17 s, over the 2 s line. A spare worker doubles the memory. |
| Kill a superseded run, or wait for it | Open, decided with the spare (#18). Waiting is the provisional rule in `docs/edit-timing.md`. |
| What the playground promises about `Int` and `Double` | Open (#17). Needed before Phase 1's golden files. |
| Edit waits as user settings | Open (#14). The scheduler already supports changing them at run time. |
| Static host | Open, needed by Phase 5. GitHub Pages serves private repositories only on paid GitHub plans, so on the current plan the repository would be public by release, or the app would go on another static host. |

## What changed on 2026-12-20

- **Phase 0 closed** with the result above. Its task list moved to `docs/phase0-results.md` and issues #1 to #7.
- **Phases 1 and 2 run in parallel.** Phase 2 doesn't depend on the trace, so it no longer waits for Phase 1.
- **Edit timing moved out of Phase 3.** The parse check and the run scheduler are built (PR #16); Phase 3 only wires them in (#14).
- **Phase 1's gate** now says where parsec's tests run (under GHC, #8), and adds two items: measuring the trace's cost in the browser build, and the decision on `Int` and `Double` before golden files are written.
- **Phase 2's gate** adds headless Firefox, and allows the documented differences from GHC (#17), since a 32-bit `Int` can never match GHC above 2^31.
- **Phase 3's gate** adds tuning the waits on a laptop, which Phase 0 never had.
- **Phase 5** gains the third-party notices (from the licence decision) and the choice of host; its size budget is already in CI.
- **Open decisions** gained the questions Phase 0 raised: heap and spare, kill or wait, `Int` and `Double`, edit waits as settings, and the host.
