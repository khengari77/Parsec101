# Phase 0 results: MicroHs in the browser

Dec 19, 2026. Branch `phase0`, issues #1 to #7. Raw numbers are in `spike/results/`; how to reproduce them is in `spike/README.md`.

## Decision

**Fallback zone: keep MicroHs, but runs after a source edit go on an explicit Run button (or a long debounce), not live.**

A warm edit of the JSON grammar takes 1.16 to 1.57 s median and 1.53 to 2.15 s at p95 in Chrome, across seven runs on the same machine. The budget for live runs is 0.5 s median and 1 s p95, so this misses by about 2x, and it is well inside the 0.5 to 2 s fallback zone. Nothing points to GHC in the browser: the download (2.44 MB brotli) is inside the go limit, and the cold start (2.4 to 2.8 s at 50 Mbit/s) is go on a fast VM but borderline otherwise: the slower VM reached 2.49 to 2.99 s without throttling, against a 3 s line, and the time starts at worker creation, so the page and UI bundle come on top.

On a slower cloud VM used after the reviews, the same build measured 1.76 to 1.80 s median at 32M. That is still the fallback zone, but close to the 2 s line, so a slow laptop, Firefox or Safari could cross it. A laptop and Safari are still to measure (`docs/roadmap.md`, "Latency budget", and #14).

Two findings qualify the decision:

- **Editing a test string is borderline, not live.** When only the examples change, nothing recompiles. The median is under the 0.5 s line for the small grammars (date 0.34 s, expr 0.47 s) but at or over it for JSON, the grammar the budget is defined on: 0.49 to 0.66 s in eight runs at 32M, and 0.85 s at 24M. The UI can still run on test-string edits after a short pause, but they are near-live, not live.
- **A better driver alone can't reach the live budget.** A warm JSON edit splits into three parts of similar size: the `import` that compiles the user's module (0.40 to 0.49 s, up to 0.77 s on the slower VM), the harness run (0.45 to 0.60 s, measured as a test-string edit), and the REPL rebuilding its type-checking state for the next expression (0.23 to 0.49 s, 20 to 40% of the edit). A driver that removed the rebuild completely would still leave compile plus run, about 0.85 to 1.07 s, above the 0.5 s line for every grammar. So live source edits would also need a faster compile (#15) and a cheaper run; the REPL glue is not where most of the time goes. My first driver attempt was slower anyway (see "Ways into the worker").

## Budget against measurements

Chrome for Testing 153.0.8010.12, headless, through Playwright 1.63. Heap 32M cells. Medium grammar is the JSON parser with its five short examples. The table shows the two full 30-edit runs. The first one's JSON file was overwritten by the second run, so its numbers come from the console output, committed as `spike/results/bench-console-30edit-run1.txt`; the second is `spike/results/bench-chrome-32M.json`. The p95 over 30 samples is the second-highest value, so treat it as rough. five shorter JSON runs later in the day (one 30-edit, four 20-edit) gave medians of 1.29 to 1.57 s and p95 of 1.76 to 2.15 s. Runs on this shared cloud VM differ by up to 25%.

| Measure | Go | Fallback | No-go | Measured | Zone |
| --- | --- | --- | --- | --- | --- |
| Warm edit to result, median | ≤ 500 ms | 0.5–2 s | > 2 s | 1163 ms / 1432 ms | Fallback |
| Same, p95 | ≤ 1 s | ≤ 3 s | > 3 s | 1534 ms / 1965 ms | Fallback |
| Cold start to first result, broadband | ≤ 3 s | ≤ 8 s | > 8 s | 2.36 s / 2.80 s at 50 Mbit/s, 20 ms | Go |
| Download, brotli | ≤ 4 MB | ≤ 8 MB | > 8 MB | 2.44 MB | Go |

**Machine.** A 4-vCPU Intel Xeon cloud VM at 2.3 GHz (Firecracker), not the mid-range laptop the budget names. I couldn't measure on a laptop, so I can't say whether these numbers are higher or lower than a laptop's.

**Build.** The benchmark ran on the parsec build before its async stack went from 4 KB to 1 MB (see QuickCheck). That setting only sizes a buffer used when the runtime yields; the wasm is byte-for-byte the same size, and an A/B run alternating the two builds (`spike/results/ab-async-stack.json`) gave JSON warm medians of 1.30 and 1.32 s with 4 KB and 1.45 and 1.29 s with 1 MB, so the difference is within the noise.

**Not measured.** Firefox and Safari: Playwright's own Firefox and WebKit builds can't be downloaded in this environment, so they were not measured here. Phase 2's gate has since added Firefox in CI (`docs/roadmap.md`). Node 22 (the same V8 engine as Chrome) gave similar numbers to Chrome and is what the QuickCheck tests use.

## All grammars, Chrome

Second 30-edit run (`spike/results/bench-chrome-32M.json`). Times are wall-clock on the main thread, from `postMessage` to the result. A warm edit here appends a comment line (`bench-page.js` alternates `-- a` and `-- b`), so the user's module recompiles but its types don't change. An edit that changes types can cost more, so treat these times as a lower bound.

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

The first 30-edit run, from its console output (`spike/results/bench-console-30edit-run1.txt`; `bench-console-earlier-runs.txt` holds the earlier 20-edit and 16M runs): warm medians 999 ms, 1163 ms and 1202 ms; p95 1262 ms, 1534 ms and 1445 ms; cold start 1.53, 1.87 and 2.14 s; 2.36 s throttled.

The expression grammar on 100 KB takes 15 s. That is parsec's `Text.Parsec.Expr` and `Token` running interpreted, not compilation; a 100 KB test string is far beyond what the playground needs, but the UI needs a timeout and an input-size warning.

**Heap size and memory.** MicroHs claims its whole heap when the worker starts (`+RTS -H`), and the heap can't grow or shrink later. A cell is 12 bytes in the 32-bit browser build, so the heap is most of the worker's memory. A bigger heap only makes garbage collection run less often; the data actually in use is much smaller (natively, the compiler still works with 4M cells).

After the reviews I timed the JSON grammar at six heap sizes in Chrome, 20 warm edits each (5 at 4M), in one session (`spike/results/heap-sweep/`). This ran on a different cloud VM from the runs above (a 2.1 GHz Xeon instead of 2.3 GHz) and is slower overall, so compare the rows with each other, not with the earlier tables. 32M ran first and last, and the two runs agree.

| Heap (cells) | Wasm memory per worker | Warm edit, median / p95 | Test-string edit, median | vs 32M |
| --- | --- | --- | --- | --- |
| 4M | 92 MB | 17.2 / 21.5 s | 6.5 s | 9.6x slower |
| 8M | 142 MB | 3.71 / 5.04 s | 1.65 s | 2.1x slower |
| 12M | 208 MB | 2.66 / 3.58 s | 1.03 s | 1.5x slower |
| 16M | 229 MB | 2.60 / 3.14 s | 0.77 s | 1.5x slower |
| 24M | 338 MB | 2.17 / 2.88 s | 0.85 s | 1.2x slower |
| 32M | 448 MB | 1.80 / 2.34 s and 1.76 / 1.97 s | 0.64 and 0.61 s | |

The memory column is approximate. It is the wasm memory size, read by hand during the sweep, and it isn't in the committed JSON. Emscripten grows the memory in steps, so the column doesn't follow 12 bytes per cell: 12M to 16M adds 21 MB, and 16M to 24M adds 109 MB. Re-measure it before sizing workers by it (#18).

Earlier, on the first VM with a 1 GB cap, 48M and 64M gave JSON medians of 0.99 and 0.96 s against 1.43 s at 32M in the same session, about a third faster. Going above 32M is fast enough to matter; what rules it out is memory. Below 12M, edits slow down sharply.

**Recommendation for Phase 2:** 32M cells, about 450 MB per worker. On the slower VM only 32M stayed in the fallback zone (1.76 to 1.80 s, about 10% under the 2 s line); 24M measured 2.17 s, which is **no-go** by the budget, and 16M and 12M are no-go too. No smaller heap is clearly in the fallback zone on both machines, so saving memory with a smaller heap costs the decision itself. Whether to keep a spare worker (another 450 MB) is open: it depends on the soft cancel noted under "Heap cap and restart", and is #18's decision.

## Sizes

Raw, gzip -9 and brotli -q 11, from `scripts/build-web.sh`.

| Build | `mhs-embed.wasm` | `mhs-embed.js` |
| --- | --- | --- |
| Stock (`base:canvhs`, as upstream's `web-mhs/Makefile`) | 1,892,846 / 1,461,566 / 1,422,836 | 117,487 / 31,404 / 27,923 |
| Parsec (`base:ghc-compat:transformers:mtl:parsec`) | 2,875,010 / 2,441,978 / 2,408,267 | 119,439 / 32,450 / 28,823 |

Embedding the packages adds about 0.98 MB to the wasm, and it barely compresses, because the embedded `.pkg` files are already compressed. The checked-in upstream build at b71de37 is 1.87 MB, which matches our stock build within 1%.

## Toolchain (issue #1)

Pinned in `spike/toolchain.env` during Phase 0 (the MicroHs pin has since moved to `6fc23994`, 0.18.3.0, with #634):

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
| **A record update through a qualified-only import fails**: `emptyDef { Tok.commentLine = "--" }` with `import qualified Text.Parsec.Token as Tok` gives `undefined value: LanguageDef` | At b71de37: import the constructor unqualified too. **Fixed upstream** (MicroHs #623, in 0.18.3.0); the workaround is gone since the pin moved to `520515c6` |

`import Text.Parsec` works in the browser build; every benchmark run uses it. The stock build was only built and sized for issue #1, not opened in a browser page; the REPL that the worker drives is the parsec build's, which works headless in Chrome and Node.

## Differences from GHC that users will see

- **`Int` is 32 bits in the browser build** (wasm32), and 64 bits under GHC and native `mhs`. `maxBound :: Int` is `2147483647`, and `read "3000000000" :: Int` gives `-1294967296` where GHC gives `3000000000`. Any parser that reads digits into `Int` disagrees with GHC above 2^31, and the native smoke test can't see it. The QuickCheck suite now has a grammar for this (`grammars/ints`), and it fails as expected: `2287659334,829139777` gives `[-2007307962,829139777]` in the browser and `[2287659334,829139777]` under GHC. Phase 1 decided to keep it: GHC's own wasm backend is wasm32 and its `Int` is 32 bits too, so the playground documents `Int` as 32-bit.
- **`Double` conversion was not correctly rounded, and was worse in the browser (fixed, see the end of this item).** Natively, MicroHs's `read` and `fromRational` are off in the last digit on some inputs (`6.111447E-22` reads as `6.111447000000001e-22`). In the browser build the error can be far larger: `read "0.3340013649"` gives `0.33400136503360056`, about 1.3e-10 off, while native `mhs` and GHC both give `0.3340013649`. Neighbouring inputs such as `0.334001365` read correctly. The digit string `3340013649` is just above 2^31, so the likely cause is the 32-bit `Int` inside the conversion; I haven't traced it in the MicroHs source. Review 2 found this with the full-number JSON generators. **Fixed upstream** in MicroHs 0.18.3.0: #629 makes `fromRational` correctly rounded, and #631 fixes the 32-bit division in `imath` behind the browser error. The pin moved to `520515c6`, and CI's QuickCheck runs the full-number generators.
- **A record update through a qualified-only import failed** at b71de37 (see the table above). Fixed upstream in 0.18.3.0.
- **Deep recursion overflows much sooner in the browser, and takes the worker down.** `return (foldr (+) 0 [1 .. n :: Int])` runs at n = 90,000 but at n = 100,000 the browser build prints `ERR: stack overflow` and the runtime exits, so the worker is replaced (a boot plus the first compile). Native `mhs` handles 100,000 and overflows at 1,000,000; GHC handles 1,000,000. Users will hit this with `foldr` over long inputs.
- **The Unicode tables differ.** MicroHs (b71de37, and still at 520515c6) classifies characters by Unicode 18.0 (`lib/Data/Char/Unicode.hs`); GHC 9.4.7, which CI compares against, uses Unicode 14.0. So `letter`, `alphaNum`, `space` and friends can disagree on characters added after 14.0, such as U+10D4A. The generators only use older characters (Arabic, accented Latin, an emoji, U+00A0 and U+2003), so this isn't tested. `isControl` differs too: MicroHs counts only U+0000 to U+001F and U+007F, while GHC also counts U+0080 to U+009F.
- **MicroHs accepts imports after declarations, and GHC doesn't.** At b71de37, and still at 520515c6, the parser takes `import` anywhere in a module body, so code that runs in the playground can fail in GHC. That is also why the QuickCheck break case that appends `import Nowhere.At.All` tests a missing module, not a syntax error.

## Ways into the worker (issue #4)

| Way | Result |
| --- | --- |
| Feed the REPL through `set_input_char` (what `web-mhs` does) | **Chosen.** Works; numbers above. The compiled base and parsec stay cached between runs, and `import Harness` again makes the REPL recheck modules by MD5 and recompile only what changed. |
| A custom entry module (`spike/hs/P101Driver.hs`) that keeps the compilation cache and runs `Harness.main` as `mhs -r` does | Works, but slower: 1.6 s for the first run in Node, growing to 3 to 6 s over five runs. It translates every cached definition each run, and the growth suggests something is retained between runs. Not pursued further in Phase 0. |
| `mhs -e` through `callMain` | Not tried. The build has no `callMain` export, and every call would reload the embedded packages (the 0.6 to 0.9 s boot) on top of the compile. |

How the REPL route works (`spike/web/mhs-session.js`; `spike/web/session-test.cjs` tests it): the worker writes `UserParser.hs`, `Harness.hs` and the examples into MEMFS, then types `import Harness` and `Harness.main`. After each command it types `:set -s`, a command that prints nothing; the REPL only reads a line once the previous one has finished, and echoes each line as it reads it, so the echo of `:set -s` marks the end. An expression marker doesn't work: after a failed import every expression fails to compile too. When only the examples changed, the session skips the import, which is why test-string edits are fast.

The session decides the outcome from the text the REPL prints. A compile error is a line in MicroHs's error format after the import: `error:` after a location or at the start of the line, or a line starting `*** Exception:` (`formatMhsError` and the REPL's `err` at the pinned commit); Phase 2 should still use a structured marker. A run is a result only if the harness's line has both its start and end markers. Review 2 found that a parser hitting `undefined`, `error` or `head []` while the harness prints left the start marker without the end one, and the session returned that broken JSON as a success. It now reports `runtime-error`, and `session-test.cjs` covers the three cases (they failed on the old code and pass now).

Breakdown of a warm edit in Node (date grammar, 32M heap): `import Harness` about 255 ms, then the first expression after it about 400 ms while the REPL rebuilds its type-checking state for the imports, then `Harness.main` about 155 ms.

## Heap cap and restart (issue #6)

- **The heap is fixed, so it is the cap for Haskell code.** MicroHs allocates its whole heap at start: 50M cells by default, which doesn't even fit in a 512 MB wasm memory. A cell is 12 bytes in the 32-bit browser build (a 4-byte pointer and an 8-byte union), so 32M cells is about 403 MB before the collector's bitmaps. The worker passes `+RTS -H32M -RTS`. The build also sets `-sMAXIMUM_MEMORY=512MB` (the stock target sets no maximum).
- **A parser that keeps memory alive hits the cap.** `Hog` (keeps an infinite list alive) ended with `ERR: Out of memory` after 10.8 s in the one recorded run (`spike/results/runaway-chrome-32M-hog-60s.json`); the worker reports a crash and the client replaces it.
- **Loops are only stopped by the timeout.** Left recursion ran for 120 s without hitting the cap (a manual run; only the 5 s runs are in `spike/results/`), and a constant-space loop never will, so the wall-clock timeout is what saves the tab. With a 5 s timeout, `Hog` also ends by timeout before it reaches the cap.
- **`many` on a parser that accepts the empty string is a runtime error.** parsec 3.1.18.0 calls `error` there ("combinator 'many' is applied to a parser that accepts an empty string", `Text/Parsec/Prim.hs` line 750), so `ManyEmpty` gives `runtime-error` and the worker survives. `results/runaway-chrome-32M-5s.json` records `"phase": "run"` for it: that run predates the fix to the missing end-marker case (f07420e), and its `ManyEmpty` row is the old misreported result.
- **Many runaways can be stopped without a new worker.** Typing Ctrl-C (`Module._set_input_char(3)`) makes MicroHs throw `UserInterrupt` at its next yield: review A stopped `Spin` and `Hog` within about 4 ms, and the next run on the same worker took 0.60 to 0.68 s in Node. `LeftRecursion` never yields, so it still needs `terminate()`. The worker doesn't use this yet (#18).
- **Each worker holds about 448 MB at 32M cells.** The wasm memory reaches that at start and stays there: 120 warm edits of the expression grammar in one session didn't grow it at all (`spike/web/leak-test.cjs`; its output isn't committed). An active worker plus a spare is close to 900 MB per tab, which is too much for v1. The heap table above gives the trade-off.
- **Replacing a worker is cheap.** `terminate()` plus switching to the spare takes under 1 ms. The next run on the replacement takes 0.85 to 0.97 s, because the spare has to compile the user's module for the first time. A new spare boots in 0.6 s in the background. The tab stayed responsive through every case.

## QuickCheck (all issues)

`spike/test/Differential.hs` generates random batches of inputs per grammar: valid ones from a generator for that grammar, mutations of them (insert, delete, replace, truncate), and random strings, with Arabic and emoji mixed in. For every batch, the browser build (the same wasm and session code the worker uses, run in Node by `spike/web/oracle.cjs`) must print exactly the JSON that GHC prints for the same grammar and harness. Each case also edits the user's module, so the runtime recompiles; about one case in five keeps the module unchanged, so the runtime takes the no-re-import path that test-string edits use; and one in ten breaks the module first, to check that the runtime reports a compile error and then recovers. Each run reports how many inputs parse and how many fail, and `checkCoverage` fails the run if fewer than 20% of the cases have an input that parses, so a generator that drifted to only failures can't pass.

**Since the reviews, values are compared whole.** The harness cuts each value's `show` to 200 characters for the UI. In the runs before the reviews the test compared that cut output, so for long values (a third of the expression grammar's valid programs) only the first 200 characters were checked. The oracle now turns the cut off and GHC renders whole values; the rows marked "whole values" below are those reruns, with GHC on parsec 3.1.18.0 built from source.

About 2,250 random cases in all, plus review 2's own reruns. Runs (logs in `spike/results/`):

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
| date, whole values | final build | 200 | Pass. 49% of inputs parse; 30% of batches non-ASCII; 18% unchanged module; 11% broken module |
| JSON, exact numbers, whole values | final build | 200 | Pass. 52% of inputs parse; 21% unchanged module |
| expr, exact numbers, whole values | final build | 200 | Pass. 56% of inputs parse; 23% unchanged module |
| ints (new), values above 2^31 | final build | 1 | **Fail, as expected: 32-bit `Int`.** `2287659334,829139777` gives `[-2007307962,829139777]`; GHC `[2287659334,829139777]` |
| JSON, full number forms (review 2's run) | final build | 158 | **Fail: browser-only `Double` error.** `0.3340013649` gives `0.33400136503360056` |

After review B of PR 13 the generators gained cases these runs didn't have: numbers below 1, `-0` and negative exponents in the exact generators, and U+00A0, U+2003 and digits right after non-ASCII text. CI's QuickCheck step ran them; the table above predates them. Since the MicroHs pin moved to 520515c6, CI runs the full-number generators instead of the exact ones.

What the failures are:

- **`Double` conversion in MicroHs is not correctly rounded.** Natively, `read "6.111447E-22" :: Double` and `fromRational (6111447 / 10^28)` give `6.111447000000001e-22` under mhs and `6.111447e-22` under GHC; `read "2.2250738585072014e-308"` differs too. In the expression grammar the difference comes through parsec's own `Token.float` arithmetic. I checked that it isn't the parsec version: GHC with parsec 3.1.18.0 built from source gives GHC's answer (`PARSEC_SRC` in the scripts runs the tests that way). The "exact" generators kept numbers to forms both read the same way, so the rest of each grammar was still compared. Fixed in MicroHs 0.18.3.0 (see above); the exact generators are gone.
- **The first expr abort ended the whole run.** That run predates the oracle restart: when the runtime died, the test hit a broken pipe instead of reporting a `crash` phase, and shrinking produced a meaningless `[""]`. The test has restarted the oracle after a crash since then.
- **The runtime aborts after many runs with a 4 KB async stack.** Emscripten saves the call stack into a 4 KB buffer (`ASYNCIFY_STACK_SIZE`) whenever the runtime yields with `emscripten_sleep`, which MicroHs does every 32 ms while computing; emscripten documents an `unreachable` trap as the symptom of a buffer that is too small. The abort didn't reproduce on a fresh runtime with the same input, which fits a yield that lands at a deep point by chance. With a 1 MB buffer, 1,200 cases ran without an abort. The final build uses 1 MB; this is strong evidence, not proof.
- Not a failure, but found on the way: the generated 100 KB expression input first failed in both GHC and MicroHs, because in this grammar `f [1, 2]` reads as indexing. The generator now wraps lists in parentheses.
- Also not a failure: review 2 measured that 37% of the expression generator's "valid" programs didn't parse, from two generator bugs (an operator followed by a `--` comment lexed as one operator, and an empty program with a trailing `;`). Both are fixed; the share that parses is now reported in every run.

What passed in every run (on whole values only in the reruns): parse results, `show` output, and parsec's error messages (positions, expected and unexpected lists) for valid inputs, mutated inputs and random strings; non-ASCII input (Arabic, emoji, accented Latin) read from MEMFS; compile-error reporting for syntax errors, a missing module and a type error, and recovery on the next run; and, in the reruns, runs on an unchanged module. Not covered: runtime errors in user code (the grammars don't throw; `session-test.cjs` covers those); a stale module, because every QuickCheck edit is a trailing comment that doesn't change the output (10 hand edits that changed a `<?>` label were all reflected); and UTF-8 in the output. The output is not always ASCII: `show` escapes values, but parsec prints `<?>` labels and `fail` messages as they are, so `(read <$> many1 digit) <?> "رقم"` puts raw Arabic in the error JSON. It comes through correctly in Node, but nothing tests it yet.

## Follow-ups

- Phase 2: a driver that keeps the REPL's type-checking state between runs would save 20 to 40% of a warm edit; reaching the live budget also needs a faster compile (#15) and a cheaper harness run. Measure it the same way before choosing between live runs and a Run button.
- Phase 1 (#17): report the MicroHs differences upstream (32-bit `Int`, `Double` rounding, qualified record update, imports after declarations), decide what the playground promises, and test UTF-8 output.
- Measure Firefox and Safari, and on a real laptop.
- Phase 2 (#18): pick the spare policy with soft cancel in the picture (32M per worker, see the heap table; `LeftRecursion` is the case that needs `terminate()`); add a boot timeout, structured markers for compile errors, a separate channel from stdin, a per-case timeout in the QuickCheck oracle, and a type-changing edit in the benchmark.
- The UI needs an input-size warning: 100 KB through `Text.Parsec.Expr` takes 15 s.
