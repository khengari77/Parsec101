# Roadmap

Six phases, each closed by an exit gate. Phase 0 decides whether the runtime is MicroHs at all, so no UI code is written before it passes. Phases 1 and 2 are proven with native and headless tests only.

The phase names below are a working breakdown of the build plan's roadmap; the plan's roadmap diagram is not in the text version, so adjust them if they differ from what you intended.

| Phase | Goal | Exit gate |
| --- | --- | --- |
| 0. Feasibility spike | MicroHs + parsec running in a browser worker, timed | Latency budget below is met, or a fallback is chosen |
| 1. parsec-traced engine | The fork, the harness and the JSON trace v1, native only | parsec's tests pass on the fork; trace invariants hold; golden files for a grammar corpus |
| 2. Browser runtime | Driver, worker protocol (with the early `compiled` message), timeouts, heap cap, spare worker | Headless (Node and Playwright) runs give JSON identical to native GHC on the corpus |
| 3. UI MVP | Leptos shell, CodeMirror source and test-string editors, edit timing (parse check and run scheduler), span highlights, ok/fail badges | Paste-and-run works end to end in Chrome and Firefox |
| 4. Trace and error views | Match tab, Trace timeline with scrubber, Error tab with commit/rewind markers, unit-test row | Views agree with the trace on the corpus; emoji and Arabic highlight correctly |
| 5. Release | Permalinks, CSP, FFI/`unsafePerformIO` rejection, service worker, GitHub Pages, perf budget in CI | Public deploy, offline after first visit, CI records size and latency |

## Phase 0: feasibility spike

What the MicroHs sources show (read at commit b71de37, 2026-12-19):

- `web-mhs/Makefile` builds the whole compiler with `mhs -temscripten_web -z ... MicroHs.Main --embed-packages base:canvhs`. The checked-in `mhs-embed.wasm` is 1.87 MB and `mhs-embed.js` is 112 KB, uncompressed.
- The `emscripten_web` target in `mhs.conf.in` uses `-sASYNCIFY` and `-sALLOW_MEMORY_GROWTH`, with no `-sMAXIMUM_MEMORY`. A heap cap therefore has to be added to our build.
- The web page drives the REPL by pushing characters into `set_input_char`, which the runtime busy-waits on with `emscripten_sleep(10)`. Its "Run" button sends `import Module` then `Module.main` to the REPL. So compile-and-run in one wasm instance already works; the open question is how fast.
- `--embed-packages` stores the contents of each package's `.pkg` file in the binary (`src/MicroHs/Embed.hs`). Embedding parsec means building it with `mcabal install` first and listing it after base.
- `Makefile.packages` lists parsec, transformers, mtl and HUnit as known to compile. parsec's library depends on base, bytestring, mtl and text; MicroHs's base provides `Data.Text` and `Data.ByteString`.
- Correction to the build plan: parsec's own test suite uses tasty and tasty-hunit, not plain HUnit, and tasty is not on MicroHs's known-to-compile list. Phase 1 has to build tasty under MicroHs or port the tests to plain HUnit.

Tasks (each is a GitHub issue in the Phase 0 milestone):

1. Pin a toolchain and reproduce the stock web build: native MicroHs at a pinned commit, a pinned emsdk, `make` in `web-mhs`, REPL working in a browser. Record raw, gzip and brotli sizes.
2. Build transformers, mtl and parsec with `mcabal` natively, and run a small parsec smoke program under `mhs`.
3. Embed the packages in the web build (`--embed-packages base:transformers:mtl:parsec`), confirm `import Text.Parsec` works in the browser REPL, and record the size increase.
4. Run the wasm build inside a Web Worker with no page UI. Write `UserParser.hs`, `Harness.hs` and the examples into MEMFS, compile and run, capture stdout. Compare three ways in: feeding the REPL through `set_input_char`, `mhs -e` via `callMain`, and a custom entry module. Find out whether compiled base and parsec stay cached between runs.
5. Benchmark with a Playwright script on three grammars (a ~20-line date parser, a ~60-line JSON parser, a ~120-line expression parser using `Text.Parsec.Token` and `Text.Parsec.Expr`): cold start, first compile, warm recompile after a one-character edit, and run time on 1 KB and 100 KB inputs. Chrome and Firefox, Safari if available, with the machine recorded.
6. Add `-sMAXIMUM_MEMORY`, check that a runaway parser hits it, and time `Worker.terminate()` plus respawn of a spare worker.
7. Write `docs/phase0-results.md` with the numbers against the budget and the go/no-go decision.

### Proposed latency budget

Measured on a mid-range laptop in Chrome, for the medium (JSON) grammar with five short examples:

| Measure | Go | Fallback zone | No-go |
| --- | --- | --- | --- |
| Warm edit to JSON result (compile + run), median | ≤ 500 ms | 0.5 to 2 s | > 2 s |
| Same, 95th percentile | ≤ 1 s | ≤ 3 s | > 3 s |
| Cold start to first result, broadband | ≤ 3 s | ≤ 8 s | > 8 s |
| Download, brotli | ≤ 4 MB | ≤ 8 MB | > 8 MB |

Why these numbers: with the planned 300 ms debounce, a 500 ms median lands results under about one second after the user stops typing, which still feels live. In the fallback zone MicroHs stays, but runs move to an explicit Run button or a longer debounce. (Phase 0 landed here; the edit timing chosen is in `docs/edit-timing.md`.) In the no-go zone, evaluate GHC in the browser before any UI work. The cold-start and size limits are loose because a service worker caches everything after the first visit.

## Edit timing (after Phase 0)

Phase 0 put code edits at 1.2 to 1.6 s, so runs can't follow every keystroke. `docs/edit-timing.md` sets when an edit starts a run: 200 ms after a test-string edit, 300 ms after a code edit that parses, 1.5 s after one that doesn't, one run at a time, and the last results kept on screen, dimmed, while a new run is in flight. Two crates implement it ahead of the UI and are tested with QuickCheck:

- `crates/parse-check`: tree-sitter-haskell in Rust, under 1 ms per keystroke in wasm, 230 KB brotli.
- `crates/edit-timing`: the run scheduler, a pure state machine with time passed in.

Remaining work is issue #14 (wire into the Phase 2 worker and the Phase 3 UI). Making code edits themselves faster is issue #15 (MicroHs's type-checking state after a reload).

## Open decisions

| Question | Recommendation |
| --- | --- |
| Project name | Keep Parsec101: it says what it is by analogy with regex101 and is easy to search for. |
| UI: Rust/Leptos or Haskell/Miso | Leptos, as planned. Miso through jsaddle-wasm needs GHC's wasm backend, which means a second Haskell toolchain and a larger bundle on top of MicroHs. Not needed until Phase 3. |
| Streams in v1 | Decided: `String` only. `ByteString` offsets would be bytes rather than code points, which complicates the trace contract. Keep the fork's offset counting stream-generic so `Text` can follow. |
| Licences | Both upstreams are permissive: MicroHs is Apache-2.0, parsec is BSD-2-Clause. Bundling both is fine if their notices ship with the app. parsec-traced must stay BSD-2-Clause. Decided: this repo is `MIT OR Apache-2.0`, the Rust convention. Apache-2.0 gives the patent grant, and MIT gives GPLv2 compatibility and a short text. |
