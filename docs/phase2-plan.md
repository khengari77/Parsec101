# Phase 2 plan: the browser runtime

Dec 20, 2026. Branch `phase2-runtime`, tracking issue #9. Agreed on Dec 20 with both decisions below taken as recommended: a 32M heap with no spare, and soft cancel (option C).

Phase 2 turns the Phase 0 spike (`spike/web/`) into the runtime the UI will use: a worker that owns one MicroHs instance, a versioned protocol to it, a worker client in Rust that handles timeouts, cancelling, crashes, the heap and the spare worker, and tests that prove the browser gives the same JSON as native GHC.

Phase 1 (the traced parsec fork, PR #23) is being built at the same time. Phase 2 is built against today's upstream parsec, which the spike already runs, and treats the harness's JSON as opaque, so the traced build plugs in later without changing the runtime (see "How the traced build plugs in").

## Exit gate

From the roadmap (revised in PR #28, which superseded #22): headless Chrome and Firefox give the same JSON as native GHC on the corpus, apart from the differences documented under #17.

Concretely, all of these pass in CI:

1. **Corpus equality.** For each grammar in `spike/grammars/` (date, json, expr, ints) and its examples, the JSON from the runtime in headless Chrome and headless Firefox, driven through the Rust worker client, is byte-identical to what GHC prints for the same harness. `ints` is run but listed as a known difference (32-bit `Int`, #17): it must differ only on inputs above 2^31.
2. **QuickCheck.** The differential test (`spike/test/Differential.hs`) drives the Phase 2 worker code, not the spike's, and passes on `date`, `json` and `expr` (the full generators, since the MicroHs pin matches GHC on `Double`), with a per-case timeout so a hang fails instead of hanging (#18).
3. **Runaways and recovery.** `Spin`, `Hog`, `LeftRecursion` and a recursion deeper than the stack each end in the documented phase (`timeout`, or `crash` with a kind); `ManyEmpty` gives every example status `exception` in a `run` document, since a parser that throws no longer ends the run; the `foldr` case from Phase 0 runs (`-K4M`); and the next run returns correct JSON, in both browsers. `ci/check-browser.cjs` gives each runaway case the ends it may have.
4. **Protocol.** Shared fixtures decode the same way in JavaScript and Rust, and a version mismatch is reported, not hung on.

WebKit runs too, but doesn't gate: Playwright's WebKit on Linux is not Safari, so its numbers would mislead.

## What exists, and what is left

From the spike, already working and tested (PR #13, PR #16):

- `spike/web/mhs-session.js`: drives the MicroHs REPL by typing into `set_input_char`, detects the end of each command with a `:set -s` echo, per-run nonce markers around the harness output, compile errors from MicroHs's own error format, and skips the re-import when only the test strings changed.
- `spike/web/worker.js`: boots MicroHs with `+RTS -H<heap>`, catches `onExit`, `onAbort` and MicroHs's fatal stderr lines as a crash, sends the early `compiled` message.
- `spike/web/client.js`: one active worker and one spare, a run queue, a wall-clock timeout per run, a boot timeout, kill-and-replace after a timeout or crash.

Left for Phase 2 (#9, #14, #18, and the roadmap):

- A protocol with a version, a handshake, structured errors and a cancel message.
- Compile diagnostics as `{ line, column, message }`, as the build plan's contract says, instead of raw REPL lines.
- Cancelling a run without killing the worker, where MicroHs allows it.
- The heap and spare policy as settings, with defaults he picks.
- User code must not reach stdin, which the REPL shares (#18).
- The worker client in Rust, since the UI is Leptos.
- Headless Firefox in CI, and the corpus gate.
- The measurements #18 asks for: a type-changing edit, memory per heap size measured properly, and cancel latency.

## Decisions

Both were open (#18) and were decided on Dec 20, 2026, as recommended below: **a 32M heap with no spare worker, and soft cancel (option C), falling back to waiting (option A) if step 4 shows an interrupted REPL isn't always safe.** Each is one setting, so a change of mind later is a one-line change. The tables are kept as the reasoning.

### 1. Heap size

MicroHs claims its whole heap when the worker starts and never gives it back, so the heap is the worker's memory. From the heap sweep in `docs/phase0-results.md` (JSON grammar, 20 warm edits each, the slower cloud VM; compare rows with each other):

| Heap (cells) | Wasm memory per worker | Warm code edit, median | Test-string edit, median | Zone (2 s line) | With a spare |
| --- | --- | --- | --- | --- | --- |
| 16M | 229 MB | 2.60 s | 0.77 s | No-go | about 460 MB |
| 24M | 338 MB | 2.17 s | 0.85 s | No-go, just over | about 680 MB |
| 32M | 448 MB | 1.76 to 1.80 s | 0.61 to 0.64 s | Fallback | about 900 MB |
| 48M (needs a 1 GB build cap) | not measured | about a third faster than 32M on the first VM | not measured | Fallback, near go | well over 1 GB |

The memory column was read by hand and is approximate; step 9 measures it properly in Chrome and Firefox before you decide for good.

**Recommendation: 32M, with no spare.** It is the only size that stayed under the 2 s line on both VMs, and without a spare it costs 450 MB, about what a heavy web app uses. 24M saves 110 MB and costs about 0.4 s on every code edit. 48M would be faster but needs a bigger build cap, and memory is the real limit.

Setting: `heap_cells` in the worker client's config (default `32M`). Anything up to 32M works with today's 512 MB build cap; more needs `build-web.sh` to raise the cap, which is one line.

### 2. What happens to a run that is superseded or runs away

Today's provisional rule (`docs/edit-timing.md`) is to wait: a newer edit waits for the busy worker, and only the 5 s timeout kills one. There is a third option the Phase 0 reviews found and the plan should weigh: MicroHs stops at its next yield when it receives Ctrl-C (`set_input_char(3)` throws `UserInterrupt`). Review A stopped `Spin` and `Hog` that way in about 4 ms, and the next run on the same worker took 0.60 to 0.68 s in Node. `LeftRecursion` never yields, so it still needs `terminate()`.

| Option | A newer edit arrives during a run | A run that loops | Memory at 32M |
| --- | --- | --- | --- |
| A. Wait (today's provisional rule) | Waits for the run to finish, up to about 1.2 to 1.8 s | Blocks the page's results for the full 5 s timeout, then a kill and a fresh worker: about 2 to 2.5 s more (0.6 to 0.9 s boot, then a first compile) | 450 MB |
| B. Kill at once, with a warm spare | Terminates the worker (under 1 ms) and runs on the spare, whose first compile takes 0.85 to 0.97 s; a new spare boots in the background | Killed at the timeout, then the same as a newer edit | about 900 MB |
| C. Cancel softly, kill only if that fails, no spare | Sends Ctrl-C; the run stops in milliseconds and the same worker, with base and parsec still loaded, takes the new run | Ctrl-C at the timeout; if it hasn't stopped within a short grace (proposed 250 ms), terminate and boot a fresh worker, about 2 to 2.5 s | 450 MB |

**Recommendation: C, with A as the fallback.** It gets B's responsiveness for nearly every case at A's memory, and only `LeftRecursion`-style loops pay the respawn. It depends on one thing that isn't proven: that an interrupted REPL is always left in a state where the next run gives the same JSON as GHC. Step 4 tests exactly that, with cancels at random points under QuickCheck. If it fails, I'll report what broke and we fall back to A, which needs no change to the runtime, only the setting.

Settings: `supersede = wait | cancel | kill` and `spare = none | warm` in the worker client's config. Option A is `wait` with `none`, B is `kill` with `warm`, C is `cancel` with `none`. The timeout itself (5 s, user-adjustable) and the cancel grace are separate settings.

If C wins, `crates/edit-timing`'s scheduler, which assumes a busy worker is waited for, needs to start the newest state at once after a cancel. That change belongs to the wiring in #14 and is small: `docs/edit-timing.md` already says only its handling of a busy worker would change.

## Design

### Pieces

```text
UI (Leptos, Phase 3)
  └─ worker client (Rust: crates/worker-client)
       ├─ protocol types (serde)          shared fixtures with the JS side
       ├─ supervisor (pure state machine) queue, run ids, timeouts, cancel, spare, crashes
       └─ web shell (web-sys)             new Worker, postMessage, timers
            │  postMessage, protocol v1
            ▼
worker (JavaScript: runtime/worker/)
  ├─ worker.js      handshake, message loop, crash detection
  ├─ guard.js       rejects source that could reach IO: MicroHs's tokens, an import allowlist
  ├─ repl-driver.js the MicroHs REPL driver, from spike/web/mhs-session.js
  └─ engine-v0.js   how to talk to the v0 harness (files in, marked JSON out)
       ▼
MicroHs wasm (spike/scripts/build-web.sh, embedded base, mtl, parsec)
```

The worker stays JavaScript: it has to load emscripten's JS loader with `importScripts`, and a Rust worker would only wrap the same calls. Everything on the main thread is Rust, so the UI uses the client directly.

### Driver choice

**The REPL driver stays.** Phase 0 compared three ways in: the REPL (chosen), a custom entry module (`spike/hs/P101Driver.hs`, slower and growing over runs) and `callMain` (would reload the embedded packages on every run). The REPL's weak points are covered by the design: commands are typed and their end detected by the `:set -s` echo, results carry nonce markers, and stdin is closed off by the guard.

A faster driver is #15's track: about two thirds of a code edit comes after the module has compiled, and only a change inside MicroHs can remove that. The worker hides the driver behind one interface (`boot`, `run`, `interrupt`), so a new driver replaces one file.

### Protocol v1

Every message carries `"protocol": 1`. Messages from the main thread:

| Message | Fields | Meaning |
| --- | --- | --- |
| `init` | `heapCells`, `engine` | Sent once, right after the worker starts; the worker loads MicroHs only after it, so the heap and the engine are settings, not URL parameters |
| `run` | `runId`, `source`, `examples`, `options` | Compile if the source changed, then run the harness; `options` goes to the engine unchanged (the cut for long values now; the entry name, trace granularity and event cap in Phase 1) |
| `cancel` | `runId` | Stop that run if it is still going (option C); ignored for any other run |

Messages from the worker:

| Message | Fields | Meaning |
| --- | --- | --- |
| `ready` | `bootMs`, `engine`, `heapCells`, `memoryBytes` | Booted; echoes the engine it loaded and reports the wasm memory size |
| `compiled` | `runId`, `ok` | Compiling ended (the early message from #14); not sent when only the examples changed |
| `result` | `runId`, `phase`, and per phase: `json`, `diagnostics`, `message`, `output`; `timings` | One per run, always, unless the worker dies |
| `crash` | `kind`, `reason` | The runtime is gone; the client must replace this worker |

Result phases from the worker: `run` (the harness JSON, passed through as a string), `compile` (`diagnostics`: a list of `{ line, column, message }` parsed from MicroHs's error format, plus the raw lines), `runtime-error` (the harness ended without a document; at first this was the parser throwing, `error`, `undefined`, `head []`, which is now an example of status `exception` in a `run` document), `rejected` (the guard refused the source, with the line and column), `cancelled`.

Phases the client adds, as the build plan's contract says: `timeout`, and `crash` with a kind: `oom` (`Out of memory`, `heap exhausted`), `stack` (`stack overflow`), `trap` (a wasm abort such as `unreachable`), `exit`, `boot` (no `ready` within the boot timeout), `load` (the scripts failed to load) or `protocol` (a version the client doesn't speak).

Rules:

- **Exactly one answer per run.** Every `run` the client sends ends in one `result`, `timeout` or `crash`, never zero and never two. A late message for a run that already has its answer is dropped.
- **Versioning.** The worker answers an `init` with an unknown major version with `crash` of kind `protocol` and stops. Fields can be added within a version; readers ignore fields they don't know. Worker and client ship in the same static bundle, so a mismatch only happens with a stale cache (Phase 5's service worker), which is why it is a clean error and not a retry loop.
- **Fixtures.** `runtime/protocol/fixtures/*.json` holds one example of every message. The JavaScript tests and the Rust serde tests both read them, so the two sides can't drift.

`docs/runtime-protocol.md` will hold the full reference; this table is its outline.

### Timeouts, cancel and kill

- **Boot timeout** (60 s, as now): no `ready` in time is a `crash` of kind `boot`, and the worker is replaced. Three boot failures in a row stop the respawning and report the failure, so a broken build can't spin the CPU forever.
- **Run timeout** (5 s, a user setting): wall-clock, starting when the run is sent to a booted worker, so time queued behind another run doesn't count (as now).
- **Cancel** (option C): the worker types Ctrl-C only while a run is in flight, so a stray Ctrl-C can never be read as input by the next command. It then waits for the REPL's prompt marker to resynchronise and answers `cancelled`. If the cancel came during the `import`, the import finishes and the module stays compiled (Ctrl-C is never sent to the import; see `docs/runtime-protocol.md`).
- **Kill:** `terminate()`, then the spare (if `spare = warm` and it is alive) or a fresh worker. A late timer or message from the killed worker can never touch its replacement; this is the stale-timeout bug from PR #13, and the supervisor's QuickCheck simulation checks it.

### Heap cap and memory

The heap is `+RTS -H<heapCells>` at boot, from `init`. The build's `-sMAXIMUM_MEMORY=512MB` stays as a second cap, so a heap setting the build can't hold fails at boot with a clear `crash`, not a slow death. `ready` reports `memoryBytes` (the wasm memory's size), so the measurements and later the UI read the real number instead of an estimate.

### Spare worker lifecycle

With `spare = warm`: the spare is spawned after the active worker's first result, so it never competes with the cold start. It boots, sends `ready`, and waits; it is never sent a run while it is the spare. On a kill it becomes the active worker and a new spare is spawned after the next result. A spare that dies is replaced the same way, and a dead spare is never promoted (as now). With `spare = none`, a kill boots a fresh worker straight away.

Pre-compiling the current module on the spare would make a kill cost only the run, but it doubles the CPU work of every edit. Not planned; mentioned in case option B is chosen and the 0.9 s first compile feels slow.

### Crash detection

Three sources, all ending in one `crash` with a kind: emscripten's `onAbort` (a wasm trap), `onExit` (the RTS exits after a fatal error), and MicroHs's own fatal stderr lines, matched exactly as in the spike (so a parser's `Debug.Trace` line that says `ERR: ...` can't fake one). The kind comes from the stderr line that came before the exit. Phase 0's `foldr` over 100,000 `Int`s overflows the stack in the browser and kills the worker; step 4 checks whether a MicroHs runtime flag for a bigger stack lets it run as it does natively, and otherwise it is reported as kind `stack` so the UI can say why.

### stdin and the guard (#18)

User code shares stdin with the REPL, so code that reads stdin would swallow the REPL's next command, and code that reads the runtime's files could forge a result. A parser of type `Parsec String () a` is pure, so it can only reach IO through an escape hatch: `unsafePerformIO` and friends, MicroHs's `_primitive`, the FFI, the `ST` constructor, or the C preprocessor, which MicroHs runs through the shell. The guard (`runtime/worker/guard.js`) runs in the worker before compiling and returns `rejected`, with a line and column. It cuts the module into tokens exactly as MicroHs's lexer does (`src/MicroHs/Lex.hs` at the pinned commit), so a comment, string or operator ends where MicroHs says it ends. It then refuses `foreign`, `_primitive` and the unsafe names wherever they are tokens, including inside `s"..."` interpolations. It also refuses `{-# LANGUAGE CPP #-}` where MicroHs would see it. Imports are checked against an allowlist (`ALLOWED` in the guard) of modules that export no way into IO: the Prelude, the pure `Control.*`, `Data.*` and `Text.*` modules, and Parsec's public modules. Anything else is refused at the module's name, including modules that don't exist; MicroHs would only have said "not found" for those. Where MicroHs would stop with a lexical error the check stops too, because the compile fails there. Two things the port can't know are refused instead: a character this browser's Unicode tables don't have (MicroHs's might call it a symbol), and `(#` nested so deeply that MicroHs's look-ahead for `#)` would take too long to check. It is a filter against accidents and permalinks, not a sandbox: the sandbox is the worker itself, which has no DOM, and the CSP in Phase 5. In Node, the test host (`runtime/node/host.cjs`) gives emscripten's glue only `node:fs` and `node:crypto`, so a module that got past the guard still can't run a program through `system()`.

This moves the guard from Phase 5 into Phase 2, because it closes #18's stdin item.

### How the traced build plugs in

The runtime treats the engine as a unit it doesn't look inside:

- **The wasm build**, from `build-web.sh`. Once PR #23 merges, `setup-native.sh` installs parsec from `parsec-traced/`, so the same build script embeds the fork with no runtime change.
- **The harness source** (`Harness.hs`), which the worker writes into MEMFS once per worker.
- **An engine adapter** in JavaScript (`engine-v0.js` now), which turns a run's examples and options into files (`ex/n`, `ex/0`…, `ex/limit`, `ex/nonce`) and finds the result between the nonce markers.

The `init` message names the engine (`{ "id": "parsec-upstream-v0", "harness": 0 }`), and `ready` echoes it. The result's `json` is passed through as a string: the runtime only checks that it parses and that its `version` is one the engine declares. The content of the JSON, trace v1 with its spans and attempts, is Phase 1's contract, tested by Phase 1's golden files and decoded by the UI.

So when Phase 1's harness lands, Phase 2's side is: rebuild (automatic after #23), and, only if the new harness reads or writes differently, an `engine-v1.js` adapter. To keep that change small, `docs/runtime-protocol.md` will also write down the harness I/O the runtime expects today (the files above, the nonce markers, `@` escaped inside the JSON). Phase 1 can follow it or change it; either way the runtime side is one file.

### Rust worker client

One crate, `crates/worker-client`, in three layers:

- `protocol`: serde types for every message, tested against the shared fixtures. No browser dependencies, so it runs in native `cargo test`.
- `supervisor`: a pure state machine, like `crates/edit-timing`'s scheduler. Events in (`run requested`, `message from worker N`, `timer fired`, `cancel`, `worker error`), commands out (`spawn`, `post`, `terminate`, `set timer`, `deliver result`). Time is passed in, so it is tested natively and deterministically.
- `web` (only on `wasm32`): the shell that turns commands into `web_sys::Worker` calls and timers and events back into the supervisor. Thin enough that the Playwright tests cover it.

The JavaScript `client.js` stays in `spike/` for the Phase 0 benchmark scripts until the end of Phase 2 and isn't extended.

## Testing

| Layer | What | Where | In CI |
| --- | --- | --- | --- |
| Protocol | Every fixture decodes in JS and Rust and round-trips in Rust; unknown fields are ignored; unknown versions refused | `runtime/test/`, `crates/worker-client/tests/` | Lint (Node tests), Rust |
| Worker, fake REPL | Message order (`ready`, `compiled` before `result`), one answer per run, diagnostics parsed from real MicroHs error lines, guard cases, cancel only while a run is in flight, crash kinds from stderr lines | `runtime/test/*.test.cjs` | Lint (Node tests) |
| Supervisor | Fixed scenarios plus a QuickCheck simulation: random runs, cancels, settings, and a simulated worker that boots slowly, fails to boot, crashes, hangs, answers late or answers twice. After every step: exactly one answer per run, no message to a dead or spare worker, at most two workers alive (one with `spare = none`), a late timer never kills a newer worker, run ids increase, boot failures back off | `crates/worker-client/tests/` | Rust (seed and scale as in `docs/ci.md`) |
| Real wasm in Node | The worker code on the real build: each grammar against the GHC output, compile, runtime and guard errors, cancel of `Spin` and `Hog`, `LeftRecursion` needing a kill, the `foldr` overflow, raw Arabic in a `<?>` label reaching the JSON as UTF-8 | `runtime/test/real/` | MicroHs job |
| Differential QuickCheck | `spike/web/oracle.cjs` switched to the Phase 2 worker code, a per-case timeout (#18), and, for option C, a property that cancels a random run at a random moment and checks the next run still equals GHC | `spike/test/Differential.hs`, `spike/web/oracle.cjs` | MicroHs job |
| Browser | Playwright with the real worker and the Rust client compiled to wasm: the corpus gate, runaways and recovery, cancel, kill and spare promotion, boot failure, protocol mismatch | `runtime/e2e/` | MicroHs job: Chrome and Firefox gate; WebKit reported only |
| Measurements | A type-changing edit, not only a comment (#18); memory per heap size from `ready`; cancel latency; Firefox next to Chrome | `runtime/e2e/bench`, written up in `docs/phase2-results.md` | Run by hand; CI keeps loose ceilings as now |

CI changes, kept out of the lines PR #23 edits (the keys, the Haskell job, and the smoke and QuickCheck steps of the MicroHs job):

- New steps at the end of the MicroHs job for the real-wasm Node tests and the Playwright runs, reusing its build and Chrome. Firefox comes from `npx playwright install firefox`, pinned by the lockfile, and is cached like Chrome.
- `crates/worker-client` joins the Rust workspace, so the Rust job checks it with no workflow change. The `web` layer builds for `wasm32-unknown-unknown` in the same step as `parse-check`.
- `wasm-bindgen-cli` is added to `ci/install-tools.sh` with a pinned version and sha256, matching the `wasm-bindgen` crate version in `Cargo.lock`.
- `runtime/**` joins the MicroHs job's input hash.
- Expected cost: about 3 to 4 more billed minutes on a pull request that touches the runtime, mostly Firefox.

## Order of work

Each step is one commit or a short series on `phase2-runtime`, with CI green at every push. I'll keep the PR as a draft until step 8 passes, then mark it ready for your review. Nothing goes to `main`.

1. **Protocol.** `docs/runtime-protocol.md`, the fixtures, the Rust `protocol` module and the JS validation, with their tests. No behaviour yet.
2. **Worker on protocol v1.** `runtime/worker/` from the spike's worker and session: the `init` handshake, the engine adapter, structured compile diagnostics, crash kinds. Fake-REPL tests. `spike/web/` is left as it is.
3. **Guard.** The source check and its tests; closes #18's stdin item.
4. **Cancel, and the stack overflow.** Soft cancel with resync and the kill fallback, tested on the real build in Node with `Spin`, `Hog` and `LeftRecursion`; the stack-size check for the `foldr` case. This step decides whether option C is viable, and I'll report the result before going on.
5. **Supervisor.** The pure state machine with the settings above, its scenarios and the QuickCheck simulation.
6. **Web shell.** The `web_sys` layer and a small test page; pin `wasm-bindgen-cli`.
7. **Oracle and Node tests on the real build.** `oracle.cjs` on the new worker code, its per-case timeout, the cancel property, and the real-wasm Node tests wired into the MicroHs job.
8. **Browser gate.** Playwright in Chrome and Firefox (WebKit reported), the corpus gate and the recovery cases, wired into CI. This is the exit gate.
9. **Measurements.** The type-changing edit, memory per heap, cancel latency, Chrome against Firefox, in `docs/phase2-results.md`. Then your two decisions become the defaults.
10. **Tidy-up.** Once PR #23 has merged: bring `main` into the branch (with your OK, since merging is yours), move the benchmark scripts onto the new worker, and remove the parts of `spike/web/` that the runtime replaced.

## What Phase 2 leaves alone

- `parsec-traced/`, `spike/hs/Harness.hs`, the trace format and golden files: Phase 1's.
- `spike/scripts/` and `spike/toolchain.env`: PR #23 changes them. If the runtime needs a build change (a bigger memory cap for a larger heap, a stack flag), it goes in `spike/scripts/build-web.sh`, which PR #23 doesn't touch, and I'll say so in the PR.
- `docs/roadmap.md`: PR #22 rewrites it; Phase 2's progress goes in #21 and #9.
- The UI and the scheduler wiring (#14, Phase 3), apart from the small scheduler change option C would need, which I'll raise on #14 rather than make here.

## Risks

| Risk | Effect | What I'll do |
| --- | --- | --- |
| An interrupted REPL is left in a bad state (half an import, a queued character) | Wrong results after a cancel, which the user can't see | Step 4 tests it on the real build, and step 7's QuickCheck cancels at random moments and compares the next run with GHC. If it fails, option A, with no runtime change |
| Phase 1's harness reads or writes differently from v0 | The runtime can't read v1 output | The engine adapter isolates it to one file, and the harness I/O is written down for Phase 1 to follow |
| Firefox is slower than Chrome | Code edits cross the 2 s line in Firefox | Step 9 measures it; the edit waits and the heap are settings, and the decision on live runs versus a Run button was already made for the fallback zone |
| The traced fork makes runs slower | Timeouts and the 100 KB warning need new numbers | Phase 1 measures the trace's cost (its gate); the timeout is a setting |
| Memory on small devices | A 450 MB worker (900 MB with a spare) fails to start on phones | `ready` reports memory; a boot failure is a clean `crash`, not a hang; the heap is a setting |
| Conflicts with PR #23 | Merge pain | Separate directories, new CI steps instead of edits to the lines #23 changes |
| CI cost | More billed minutes | Firefox only in the MicroHs job, which is reused when its inputs haven't changed |

## Not in Phase 2

- A faster compile or a new driver inside MicroHs (#15).
- The supported-subset doc and what the playground promises about `Int` and `Double` (#17, Phase 1).
- The Leptos UI, the scheduler wiring and badges (Phase 3, #14).
- Permalinks, the CSP and the service worker (Phase 5).
