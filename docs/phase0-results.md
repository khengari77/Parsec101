# Phase 0 results: MicroHs in the browser

Dec 19, 2026. Branch `phase0`, issues #1 to #7. Raw numbers are in `spike/results/`; how to reproduce them is in `spike/README.md`.

## Decision

**Fallback zone: keep MicroHs, but runs after a source edit go on an explicit Run button (or a long debounce), not live.**

A warm edit of the JSON grammar takes 1.16 to 1.57 s median and 1.53 to 2.15 s at p95 in Chrome, across seven runs on the same machine. The budget for live runs is 0.5 s median and 1 s p95, so this misses by about 2x, and it is well inside the 0.5 to 2 s fallback zone. Nothing points to GHC in the browser: the download (2.44 MB brotli) and the cold start (2.4 to 2.8 s at 50 Mbit/s) are both inside the go limits.

Two findings soften the decision:

- **Editing a test string is already live.** When only the examples change, nothing recompiles, and a result comes back in 0.34 to 0.65 s. The UI can run on every test-string edit and keep the Run button for source edits.
- **Most of a warm edit is REPL overhead, not compilation.** Compiling the user's module takes 0.36 to 0.47 s. The rest (0.8 to 0.9 s) is the REPL rebuilding its type-checking state for the next expression and running it. A purpose-built driver that keeps that state could plausibly reach the go zone; my first attempt at one was slower (see "Ways into the worker"), so this stays a Phase 2 task, not a result.

## Budget against measurements

Chrome for Testing 153.0.8010.12, headless, through Playwright 1.63. Heap 32M cells. Medium grammar is the JSON parser with its five short examples. The table shows the two full 30-edit runs; five shorter JSON runs later in the day (one 30-edit, four 20-edit) gave medians of 1.29 to 1.57 s and p95 of 1.76 to 2.15 s. Runs on this shared cloud VM differ by up to 25%.

| Measure | Go | Fallback | No-go | Measured | Zone |
| --- | --- | --- | --- | --- | --- |
| Warm edit to result, median | ≤ 500 ms | 0.5–2 s | > 2 s | 1163 ms / 1432 ms | Fallback |
| Same, p95 | ≤ 1 s | ≤ 3 s | > 3 s | 1534 ms / 1965 ms | Fallback |
| Cold start to first result, broadband | ≤ 3 s | ≤ 8 s | > 8 s | 2.36 s / 2.80 s at 50 Mbit/s, 20 ms | Go |
| Download, brotli | ≤ 4 MB | ≤ 8 MB | > 8 MB | 2.44 MB | Go |

**Machine.** A 4-vCPU Intel Xeon cloud VM at 2.3 GHz (Firecracker), not the mid-range laptop the budget names. I couldn't measure on a laptop, so I can't say whether these numbers are higher or lower than a laptop's.

**Build.** The benchmark ran on the parsec build before its async stack went from 4 KB to 1 MB (see QuickCheck). That setting only sizes a buffer used when the runtime yields; the wasm is byte-for-byte the same size, and an A/B run alternating the two builds (`spike/results/ab-async-stack.json`) gave JSON warm medians of 1.30 and 1.32 s with 4 KB and 1.45 and 1.29 s with 1 MB, so the difference is within the noise.

**Not measured.** Firefox and Safari: Playwright's own Firefox and WebKit builds can't be downloaded in this environment, so issue #5's other browsers are still open. Node 22 (the same V8 engine as Chrome) gave similar numbers to Chrome and is what the QuickCheck tests use.

## All grammars, Chrome

Second 30-edit run (`spike/results/bench-chrome-32M.json`). Times are wall-clock on the main thread, from `postMessage` to the result.

| | date (21 lines) | JSON (71 lines) | expr (154 lines, `Token` + `Expr`) |
| --- | --- | --- | --- |
| Worker boot (wasm load, embedded packages) | 924 ms | 842 ms | 699 ms |
| Cold start to first result | 2.21 s | 2.49 s | 2.14 s |
| First compile and run | 1.29 s | 1.64 s | 1.44 s |
| Warm edit, median / p95 | 1.19 / 1.62 s | 1.43 / 1.96 s | 1.24 / 1.54 s |
| of which compiling the module (median) | 358 ms | 472 ms | 426 ms |
| Test-string edit, no recompile (median) | 344 ms | 598 ms | 473 ms |
| 1 KB input, unchanged source | 217 ms | 530 ms | 632 ms |
| 100 KB input, unchanged source | 1.95 s | 2.46 s | 15.3 s |

The first 30-edit run, from the console log (`spike/results/bench-console-earlier-runs.txt` holds the earlier 20-edit and 16M runs): warm medians 999 ms, 1163 ms and 1202 ms; p95 1262 ms, 1534 ms and 1445 ms; cold start 1.53, 1.87 and 2.14 s; 2.36 s throttled.

The expression grammar on 100 KB takes 15 s. That is parsec's `Text.Parsec.Expr` and `Token` running interpreted, not compilation; a 100 KB test string is far beyond what the playground needs, but the UI needs a timeout and an input-size warning.

**Heap size.** The heap is fixed at start (`+RTS -H`). 16M cells is slower (JSON warm median 1.68 s), because the collector runs more. 32M is the largest that starts under the 512 MB memory cap. With a 1 GB cap, 48M and 64M gave 0.99 s and 0.96 s medians on JSON, so a bigger heap buys little and costs a lot of memory per tab. 32M stays.

## Sizes

Raw, gzip -9 and brotli -q 11, from `scripts/build-web.sh`.

| Build | `mhs-embed.wasm` | `mhs-embed.js` |
| --- | --- | --- |
| Stock (`base:canvhs`, as upstream's `web-mhs/Makefile`) | 1,892,846 / 1,461,566 / 1,422,836 | 117,487 / 31,404 / 27,923 |
| Parsec (`base:ghc-compat:transformers:mtl:parsec`) | 2,875,010 / 2,441,978 / 2,408,267 | 119,439 / 32,450 / 28,823 |

Embedding the packages adds about 0.98 MB to the wasm, and it barely compresses, because the embedded `.pkg` files are already compressed. The checked-in upstream build at b71de37 is 1.87 MB, which matches our stock build within 1%.

## Toolchain (issue #1)

Pinned in `spike/toolchain.env`:

- MicroHs `b71de37b` (0.18.2.0), built natively with gcc 13.3 in 10 s and installed with `make install`.
- emsdk 7.0.5.
- Hackage tarballs with sha256, installed with `mcabal install` from the unpacked directory: ghc-compat 0.5.11.0, transformers 0.6.2.0, mtl 2.3.2, parsec 3.1.18.0. `mcabal update` reads Stackage, which this environment can't reach, so the setup script doesn't use it.
- canvhs `ed7e5e8`, only to reproduce the stock build.

## parsec under MicroHs (issues #2 and #3)

All three grammars compile under native `mhs` and print byte-identical JSON to GHC 9.4.7 on their examples, including parsec's error messages. GHC uses its bundled parsec 3.1.16.1 and MicroHs uses 3.1.18.0; rerun with GHC on parsec 3.1.18.0 built from source (`PARSEC_SRC=.../parsec-3.1.18.0/src`), the output is identical too.

What it took:

| Problem | Fix or workaround |
| --- | --- |
| mtl 2.3.1 fails: `forall k (r :: k)` in an instance head (kind variables) | mtl 2.3.2, which has a MicroHs code path |
| transformers 0.6.1.1's cabal file uses `!impl(ghc>=7.9)`, which is true under mhs, so it builds the `legacy/pre709` modules and `Data.Functor.Identity` is defined twice | transformers 0.6.2.0, whose condition is `impl(ghc<7.9)` |
| Embedding ghc-compat makes the web build compile every FFI stub of the package; `waitpid` is declared in `sys/wait.h` under emscripten, not `unistd.h` | `spike/web/emcc-compat.h`, force-included for C files only |
| **A record update through a qualified-only import fails**: `emptyDef { Tok.commentLine = "--" }` with `import qualified Text.Parsec.Token as Tok` gives `undefined value: LanguageDef` | Import the constructor unqualified too (see the expr grammar). This is ordinary `Text.Parsec.Token` usage, so users will hit it; worth reporting upstream |

`import Text.Parsec` works in the browser build; every benchmark run uses it.

## Ways into the worker (issue #4)

| Way | Result |
| --- | --- |
| Feed the REPL through `set_input_char` (what `web-mhs` does) | **Chosen.** Works; numbers above. The compiled base and parsec stay cached between runs, and `import Harness` again makes the REPL recheck modules by MD5 and recompile only what changed. |
| A custom entry module (`spike/hs/P101Driver.hs`) that keeps the compilation cache and runs `Harness.main` as `mhs -r` does | Works, but slower: 1.6 s for the first run in Node, growing to 3 to 6 s over five runs. It translates every cached definition each run, and the growth suggests something is retained between runs. Not pursued further in Phase 0. |
| `mhs -e` through `callMain` | Not tried. The build has no `callMain` export, and every call would reload the embedded packages (the 0.6 to 0.9 s boot) on top of the compile. |

How the REPL route works (`spike/web/mhs-session.js`): the worker writes `UserParser.hs`, `Harness.hs` and the examples into MEMFS, then types `import Harness` and `Harness.main`. After each command it types `:set -s`, a command that prints nothing; the REPL only reads a line once the previous one has finished, and echoes each line as it reads it, so the echo of `:set -s` marks the end. An expression marker doesn't work: after a failed import every expression fails to compile too. When only the examples changed, the session skips the import, which is why test-string edits are fast.

Breakdown of a warm edit in Node (date grammar, 32M heap): `import Harness` about 255 ms, then the first expression after it about 400 ms while the REPL rebuilds its type-checking state for the imports, then `Harness.main` about 155 ms.

## Heap cap and restart (issue #6)

- **The heap is fixed, so it is the cap for Haskell code.** MicroHs allocates its whole heap at start: 50M cells by default, which doesn't even fit in a 512 MB wasm memory. The worker passes `+RTS -H32M -RTS`. The build also sets `-sMAXIMUM_MEMORY=512MB` (the stock target sets no maximum).
- **A parser that keeps memory alive hits the cap.** `Hog` (keeps an infinite list alive) ends with `ERR: Out of memory` after 9.5 to 10.8 s; the worker reports a crash and the client replaces it.
- **Loops are only stopped by the timeout.** Left recursion ran for 120 s without hitting the cap, and a constant-space loop never will, so the wall-clock timeout is what saves the tab. With a 5 s timeout, `Hog` also ends by timeout before it reaches the cap.
- **parsec catches `many` on an empty parser** by itself; the worker survives and returns a normal result.
- **Each worker holds about 448 MB.** The wasm memory reaches 448 MB at start with a 32M-cell heap and stays there: 120 warm edits of the expression grammar in one session didn't grow it at all. An active worker plus a spare is therefore close to 900 MB per tab, which is too much for v1. Phase 2 should pick between a smaller heap (16M cells was 1.2 to 1.45x slower on warm edits) and no spare (a replacement then costs a 0.6 s boot on top of the first compile).
- **Replacing a worker is cheap.** `terminate()` plus switching to the spare takes under 1 ms. The next run on the replacement takes 0.85 to 0.97 s, because the spare has to compile the user's module for the first time. A new spare boots in 0.6 s in the background. The tab stayed responsive through every case.

## QuickCheck (all issues)

`spike/test/Differential.hs` generates random batches of inputs per grammar: valid ones from a generator for that grammar, mutations of them (insert, delete, replace, truncate), and random strings, with Arabic and emoji mixed in. For every batch, the browser build (the same wasm and session code the worker uses, run in Node by `spike/web/oracle.cjs`) must print exactly the JSON that GHC prints for the same grammar and harness. Each case also edits the user's module, so the runtime recompiles, and one case in ten breaks the module first, to check that the runtime reports a compile error and then recovers.

About 1,650 random cases in all. Runs (logs in `spike/results/`):

| Grammar and generators | Build | Cases | Result |
| --- | --- | --- | --- |
| date | parsec, 4 KB async stack | 200 | Pass. 36% of batches had Arabic or emoji input; 12% broke the module first |
| JSON, full number forms | parsec, 4 KB async stack | 14 | **Fail: MicroHs `Double` conversion.** Shrunk to the input `6.111447E-22`: GHC gives `JNumber 6.111447e-22`, the browser build `JNumber 6.111447000000001e-22` |
| expr, full number forms | parsec, 4 KB async stack | 31 | **Fail: the runtime aborted** (`RuntimeError: unreachable`) |
| expr, full number forms | parsec, 4 KB async stack | 15 | **Fail: MicroHs `Double` arithmetic.** `298.404350e-138` gives `2.9840434999999997e-136`, GHC `2.9840435e-136` |
| JSON, exact numbers | parsec, 4 KB async stack | 191 | **Fail: the runtime aborted** after 191 passing cases; the case passed again on a fresh runtime |
| JSON, exact numbers | 1 MB async stack, assertions on | 300 | Pass |
| expr, exact numbers | 1 MB async stack, assertions on | 300 | Pass |
| JSON, exact numbers | parsec, 1 MB async stack (final build) | 300 | Pass |
| expr, exact numbers | parsec, 1 MB async stack (final build) | 300 | Pass |

What the failures are:

- **`Double` conversion in MicroHs is not correctly rounded.** Natively, `read "6.111447E-22" :: Double` and `fromRational (6111447 / 10^28)` give `6.111447000000001e-22` under mhs and `6.111447e-22` under GHC; `read "2.2250738585072014e-308"` differs too. In the expression grammar the difference comes through parsec's own `Token.float` arithmetic. I checked that it isn't the parsec version: GHC with parsec 3.1.18.0 built from source gives GHC's answer (`PARSEC_SRC` in the scripts runs the tests that way). The "exact" generators keep numbers to forms both read the same way, so the rest of each grammar is still compared.
- **The runtime aborts after many runs with a 4 KB async stack.** Emscripten saves the call stack into a 4 KB buffer (`ASYNCIFY_STACK_SIZE`) whenever the runtime yields with `emscripten_sleep`, which MicroHs does every 32 ms while computing; emscripten documents an `unreachable` trap as the symptom of a buffer that is too small. The abort didn't reproduce on a fresh runtime with the same input, which fits a yield that lands at a deep point by chance. With a 1 MB buffer, 1,200 cases ran without an abort. The final build uses 1 MB; this is strong evidence, not proof.
- Not a failure, but found on the way: the generated 100 KB expression input first failed in both GHC and MicroHs, because in this grammar `f [1, 2]` reads as indexing. The generator now wraps lists in parentheses.

What passed in every run: parse results, `show` output, and parsec's error messages (positions, expected and unexpected lists) for valid inputs, mutated inputs and random strings; non-ASCII input (Arabic, emoji, accented Latin) read from MEMFS; compile-error reporting for syntax errors, a missing module and a type error, and recovery on the next run; and recompilation after every edit.

## Follow-ups

- Phase 2: a driver that keeps the REPL's type-checking state between runs, aiming at the live budget. Measure it the same way before choosing between live runs and a Run button.
- Phase 1: report the qualified record-update failure and the `read :: Double` rounding upstream, and decide whether the trace engine renders `Double` values itself.
- Measure Firefox and Safari, and on a real laptop.
- Phase 2: about 448 MB of wasm memory per worker is too much with a spare worker; pick a smaller heap or drop the spare.
- The UI needs an input-size warning: 100 KB through `Text.Parsec.Expr` takes 15 s.
