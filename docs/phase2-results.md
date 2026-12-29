# Phase 2 results: the browser runtime

Dec 20, 2026. Branch `phase2-runtime`, plan in [phase2-plan.md](phase2-plan.md), protocol in [runtime-protocol.md](runtime-protocol.md).

The runtime does what the plan asked, with the two decisions as defaults: a 32M heap with no spare worker, and soft cancel (Ctrl-C, then terminate if the cancel isn't answered in 3 s). Two things came up that the plan didn't expect: Ctrl-C can kill MicroHs's REPL, and the REPL gets slower with every compile. Both have fixes in the runtime.

Numbers below are from Chrome for Testing 153 (headless) on a 4-CPU Intel Xeon cloud VM at 2.3 GHz, the same kind of machine as Phase 0. Firefox numbers come from the CI gate only, because Firefox can't be installed on that VM. No laptop numbers yet.

## Findings

### Ctrl-C outside an evaluation ends the REPL

MicroHs's REPL catches exceptions only while it evaluates an expression. A Ctrl-C that lands while it imports, compiles or waits for a line ends the REPL with `uncaught exception: user interrupt`, and the worker is lost. A stress test of random cancels on the real build hit this within 30 cancels. The worker now sends Ctrl-C only while the harness itself runs, at most once per run, and holds the evaluation open until a late interrupt has landed ([how a cancel works](runtime-protocol.md#how-a-cancel-works)). After the fix, the same stress test ran 240 cancels with no crash and no hang.

### Every compile makes later edits slower

On a fresh worker a JSON code edit took 722 ms in Node (211 ms import, 498 ms harness); after 68 edits the same edit took 1,666 ms (670 ms import, 995 ms harness). That is about 14 ms more per earlier edit, growing in a straight line, with or without cancels. The REPL's `:clear` would reset it but leaves the REPL unable to find the Prelude. So the client replaces an idle worker after 20 compiles (`recycle_after`). Over 40 rounds of edits in Chrome:

| JSON grammar, 40 edits of each kind | Recycle after 20 (default) | Never recycle |
| --- | --- | --- |
| Code edit, comment only: median / p95 | 1,238 / 1,417 ms | 1,726 / 2,774 ms |
| Code edit, type changes: median / p95 | 1,186 / 1,811 ms | 1,628 / 2,851 ms |
| Test-string edit: median / p95 | 381 / 524 ms | 624 / 973 ms |
| Cancel a running loop: median / max (5) | 41 / 86 ms | 342 / 770 ms |

The recycled column includes the runs that waited for a new worker's boot. Phase 0's JSON warm edit median was 1.16 to 1.57 s, so a code edit is still above the 500 ms target; that stays the Run-button zone Phase 0 settled on. The type-changing edit (#18) costs no more than a comment edit.

### Stack: a bigger MicroHs stack helps `Int`, not `Integer`

With `+RTS -K4M` (evaluation stack of 4M slots), `foldr (+) 0 [1 .. 1000000 :: Int]` runs and matches native `mhs`; Phase 0 died at 100,000. A `foldr` over about 1,000 or more `Integer`s still overflows, but in the browser's own native stack (`RangeError: Maximum call stack size exceeded`), not MicroHs's; a wasm build with native exception handling for `setjmp` didn't change that. The worker reports it as a crash of kind `stack` and the client boots a new worker (1.5 s in Chrome until the next answer). The UI can say why. This belongs with #17.

Fixed upstream since: MicroHs #634 makes `Integer` a data type, so the chain is evaluated on MicroHs's own stack. At the pin `6fc23994`, in Node on the web build, `foldr (+) 0 [1 .. n]` over `Integer`s runs for n = 100,000 and 1,000,000, and an `Integer` `chainl1` over 30,000 terms runs; 10,000,000 is a clean MicroHs `stack overflow` (kind `stack`). `real.cjs` and the runtime e2e check that the long chains run.

### Left recursion can be cancelled

Phase 0 expected the left-recursive parser to never yield. It does respond to Ctrl-C, in Node and in Chrome: the three runaway parsers (a spin, a memory hog, left recursion) all time out and the same worker answers the next run, with cancel latencies of 15 to 120 ms once they run.

### Cancel latency depends on where the run is

A cancel while the user's code runs takes tens of milliseconds. A cancel that arrives while the module or the harness expression compiles waits for that compile, because Ctrl-C there would end the REPL: a median of 351 ms and up to 1.1 s on a fresh worker, and up to about 1.6 s under CPU load. That is why the grace before terminating is 3 s and not the plan's 1.5 s.

### Memory per worker

The size of the wasm linear memory after boot, with `-K4M` (reported in the worker's `ready` message as `memoryBytes`; it is the module's own memory, so it is the same in every browser):

| Heap | Memory |
| --- | --- |
| 8M | 171 MiB |
| 16M | 274 MiB |
| 24M | 338 MiB |
| 32M (default) | 448 MiB |

Without `-K4M` the same measure gave 142 MiB at 8M and 229 MiB at 16M, so the bigger stack costs 29 to 45 MiB there; at 32M the total is the 448 MiB Phase 0 measured. With no spare worker, one tab holds one worker, and during a recycle or after a crash the old one is terminated before the new one boots.

### Browser gate

The gate (`runtime/e2e/e2e.cjs`) runs in Chrome and Firefox in CI through the Rust client: the corpus answers match GHC for the date, JSON and expression grammars, a syntax error, `error`, a rejected `unsafePerformIO`, an Arabic label, the three runaways, a superseded run, a cancel, a stack crash and recovery, recycling, and a worker that speaks another protocol version. In Chrome: 1.6 s from a cold page to the first answer, 1.2 s for a run that supersedes one in flight, 42 ms for a cancel, 1.5 s from a crash to the next answer, 1.4 s after a recycle.

Firefox results: see the `e2e-firefox.json` artifact of the first green CI run on this branch.

## Checks behind this

- Rust: 16 supervisor scenarios, 5 fixture round trips, and a QuickCheck simulation of whole sessions (random runs, cancels, crashes, slow and lost workers, recycling, config changes) checking that every run gets exactly one answer and no command is out of place. Four planted bugs in the supervisor were each caught.
- JavaScript: 43 unit tests against a fake REPL, and `runtime/test/real/real.cjs` against the real build in Node.
- `spike/test/Differential.hs` now cancels the first run of one case in five, at a random moment, and checks the next run still matches GHC.

## Left open

- Laptop and Safari numbers (#14, `docs/roadmap.md`).
- `Integer` recursion depth (#17): fixed upstream by MicroHs #634, now in the pin.
- Whether 20 compiles is the best recycle point; only 20 and never were measured, and the setting is one number.
