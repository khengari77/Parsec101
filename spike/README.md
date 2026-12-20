# Phase 0 spike

Everything needed to reproduce the Phase 0 results in `docs/phase0-results.md`.
Nothing here is product code; Phase 2 rewrites the runtime properly.

| Path | What it is | Issue |
| --- | --- | --- |
| `toolchain.env` | Pinned MicroHs commit, emsdk version, Hackage packages with sha256 | #1, #2 |
| `scripts/setup-native.sh` | Builds and installs native MicroHs, the packages and the emsdk | #1, #2 |
| `scripts/install-fork.sh` | Installs `parsec-traced/` into `~/.mcabal` and records its hash, which `build-web.sh` checks | #8 |
| `scripts/smoke-native.sh` | Compiles each grammar with `mhs` and with GHC and compares the output | #2 |
| `scripts/build-web.sh` | Web builds: `stock` (as upstream), `parsec` (our flags, packages embedded), `driver` (custom entry) | #1, #3, #6 |
| `grammars/{date,json,expr}` | The three benchmark grammars (`UserParser.hs`) and five short examples each | #5 |
| `grammars/ints` | Integers read into `Int`; only for the QuickCheck test of the 32-bit `Int` difference | all |
| `hs/Harness.hs` | Runs `parser` on every example and prints one JSON line (pre-v1 contract) | #4 |
| `hs/P101Driver.hs` | Custom entry point that replaces the REPL (tried, slower, see results) | #4 |
| `web/mhs-session.js` | Drives the MicroHs REPL headlessly through `set_input_char` | #4 |
| `web/worker.js`, `web/client.js` | The Web Worker and the main-thread client: spare worker, timeout, kill-and-replace | #4, #6 |
| `web/oracle.cjs`, `web/node-run.cjs`, `web/leak-test.cjs` | The web build in Node: QuickCheck oracle, quick timing, memory over many runs | #4, #6 |
| `web/session-test.cjs` | Session tests: runtime errors, recovery, examples-only edits, the value-length limit, faked result markers | #4 |
| `web/client.test.cjs` | Unit tests of the worker client with a fake `Worker`: boot failures, dead spares, queued runs, timeouts (`node --test`) | #4, #6 |
| `web/emcc-compat.h` | Header the web build force-includes so ghc-compat's `waitpid` stub compiles | #3 |
| `bench/` | Playwright benchmark (`bench.cjs`), runaway cases (`runaway.cjs`, `runaway/*.hs`), input generator | #5, #6 |
| `test/Differential.hs`, `test/gen/*/Gen.hs` | QuickCheck: the browser build must print exactly what GHC prints | all |
| `web/test/` | `node --test spike/web/test/*.test.cjs`: the early `compiled` message, against a fake REPL | #14 |
| `results/` | Raw JSON from the runs reported in `docs/phase0-results.md` | #5, #6 |

## Prerequisites

gcc, make, git, curl, python3 and brotli for the builds; bc for the smoke test;
GHC with QuickCheck for the tests (they compile `parsec-traced/` from source);
Node 22 and Playwright for the benchmark (`spike/bench/package.json`), plus
Chrome for Testing. Versions are in `toolchain.env`.

## Reproducing

```sh
# 1. Toolchain (native MicroHs into ~/.mcabal, packages, canvhs, emsdk)
spike/scripts/setup-native.sh ~/p101-deps
#    After changing parsec-traced/, reinstall just the fork (build-web.sh
#    refuses to build with a stale one):
spike/scripts/install-fork.sh ~/p101-deps

# 2. Native smoke test: mhs and GHC (needs ghc) give the same JSON
spike/scripts/smoke-native.sh

# 3. Web builds; prints raw, gzip and brotli sizes
spike/scripts/build-web.sh ~/p101-deps ~/p101-build stock
spike/scripts/build-web.sh ~/p101-deps ~/p101-build parsec 512MB

# 4. Serve the spike with the build and generated inputs
spike/scripts/serve-site.sh ~/p101-build ~/p101-site 8101 &

# 5. Benchmark and runaway tests in Chrome through Playwright
node spike/bench/bench.cjs http://127.0.0.1:8101 /path/to/chrome results.json 32M 30
node spike/bench/runaway.cjs http://127.0.0.1:8101 /path/to/chrome runaway.json 32M 5000

# 6. Session tests (runtime errors, recovery, examples-only edits)
node spike/web/session-test.cjs ~/p101-build/parsec

# 7. QuickCheck differential tests (needs ghc with QuickCheck, and node).
#    With no grammars it runs the ones that must pass: date json:json-exact
#    expr:expr-exact (GRAMMAR:GENERATORS; the -exact generators avoid the known
#    MicroHs Double rounding difference). GHC compiles the same parsec as
#    MicroHs, parsec-traced/ from this repository.
spike/scripts/quickcheck.sh ~/p101-build/parsec 200
#    These are expected to FAIL, showing the known differences (#17):
#    json and expr (Double rounding) and ints (32-bit Int).
spike/scripts/quickcheck.sh ~/p101-build/parsec 200 json expr ints
```

The worker takes the MicroHs heap size in cells as a URL parameter (`heap=32M`),
passed to the runtime as `+RTS -H32M -RTS`. With the 512 MB memory cap, 32M is
the largest heap that starts.
