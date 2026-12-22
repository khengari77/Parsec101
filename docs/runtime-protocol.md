# Runtime protocol

The messages between the worker client (main thread, `crates/worker-client`) and the runtime worker (`runtime/worker/`), and the files the worker exchanges with the harness inside MicroHs. Version 1. The plan behind it is `docs/phase2-plan.md`.

`runtime/protocol/fixtures/` holds one example of every message. The JavaScript checks (`runtime/worker/protocol.js`) and the Rust types (`crates/worker-client/src/protocol.rs`) are both tested against it, so a change to one side that the other doesn't follow fails a test. Change a message here, in the fixtures, and on both sides, in the same commit.

## Rules

- Every message is one JSON object with `"protocol": 1` and a `type`.
- A message with another `protocol` number is a **version mismatch**, reported as such (a `crash` of kind `protocol`). The client then stops at once: it doesn't replace the worker, and every waiting run gets that crash as its answer. Worker and client ship in the same static bundle, so this only happens with a stale cache.
- An optional field that is `null` counts as absent.
- Fields a side doesn't know are ignored, so fields can be added within version 1. Removing a field, renaming one, or changing what one means needs version 2.
- **Exactly one answer per run.** Every `run` the client sends ends in one `result` from the worker, or in a `timeout` or `crash` that the client reports itself. A message for a run that already has its answer is dropped.
- Run ids are positive, at most 2^53 - 1 (JavaScript's largest safe integer), and increase for the life of the client, across workers.

## Main thread to worker

| `type` | Fields | Meaning |
| --- | --- | --- |
| `init` | `heap` (string, `+RTS -H` syntax: `32M`), `stack` (optional, `+RTS -K` syntax: `4M`), `engine` (`id`, `buildUrl`, `harnessUrl`, `harnessVersion`) | Sent once, first. The worker loads MicroHs only after it. |
| `run` | `runId`, `source`, `examples` (list of strings), `options` (object, optional) | Compile the source if it changed since the last good compile, then run the harness on the examples. A lone surrogate in `source` or an example is written to the file as U+FFFD, since MicroHs can't read one back. `options` goes to the engine. For harness version 1: `limit` (characters of each `show`n value to keep, 0 for all, default 200), `cap` (the trace's event cap, default 2000) and `tokens` (`true` for token events, default `false`). |
| `cancel` | `runId` | Stop that run if it is still going. Ignored for any other run. |

## Worker to main thread

| `type` | Fields | Meaning |
| --- | --- | --- |
| `ready` | `bootMs`, `engine` (`id`, `harnessVersion`), `heap`, `stack` (if `init` set one), `memoryBytes` | Booted and takes runs. `memoryBytes` is the wasm memory's size. |
| `compiled` | `runId`, `ok`, `cached` (optional) | Compiling ended, before the harness runs. When the worker already holds the module (only the examples changed) the import is skipped and this is sent with `cached: true` and `ok: true`, so the client always knows when the harness starts. Sent also when a cancel came during the compile: the compile ran to its end and the worker keeps the module, then answers `cancelled`; if the compile failed it answers with the `compile` result instead, since the client won't ask for that module again. The client counts only uncached ones as compiles. |
| `result` | `runId`, `phase`, the phase's fields, `timings` | The run's answer. |
| `crash` | `kind`, `reason` | The runtime is gone. The client terminates and replaces this worker. |

### Result phases

| `phase` | Fields | When |
| --- | --- | --- |
| `run` | `json` | The harness ran. `json` is its document as a string; the runtime checks only its head (below), and the client decodes the rest. |
| `compile` | `diagnostics`, `output` | The module didn't compile. |
| `runtime-error` | `message`, `output` | The harness ended without a document: it couldn't read an `ex/` file, or an exception it doesn't catch ended it. An example whose parser throws (`error`, `undefined`, `head []`) is not one: it is an example of status `exception` in a `run` document. |
| `rejected` | `diagnostics` | The source guard refused the module before compiling. |
| `cancelled` | none | Stopped by a `cancel`. |

A diagnostic is `{ "line", "column", "message" }`. Lines and columns count from 1; either can be `null`, because MicroHs gives some errors without a location. `timings` holds milliseconds for whichever parts ran: `write`, `compile`, `run`, `total`.

### Crash kinds

| `kind` | From |
| --- | --- |
| `oom` | MicroHs's `ERR: Out of memory` or `heap exhausted` |
| `stack` | MicroHs's `ERR: stack overflow` |
| `trap` | a wasm trap or emscripten abort (`unreachable`) |
| `exit` | the runtime exited for another reason |
| `load` | the MicroHs scripts or the harness failed to load |
| `protocol` | a message with another protocol version |
| `internal` | the worker's own code failed |

The client adds two outcomes the worker can't report itself: `timeout` (no answer within the run timeout) and a crash of kind `boot` (no `ready` within the boot timeout).

## How a cancel works

The worker stops a run with Ctrl-C (`set_input_char(3)`), which makes MicroHs throw `UserInterrupt` at its next check, about every 32 ms while it evaluates. The REPL catches exceptions only while it evaluates an expression; an interrupt that lands while it imports, compiles or reads a line ends the REPL ("uncaught exception: user interrupt"). A random-cancel stress test on the real build hit that within 30 cancels before the rules below. So (`runtime/worker/runtime.js`, `harnessMain`):

- The harness runs inside one long evaluation, the serve loop (see "Harness I/O"), which reads a request line for each run and catches the interrupt for each request. Each request prints `@@RUN<token>@@` before it calls `Harness.main`, and `@@DONE<token>@@` once it is over. The token is a fresh one, not the nonce: the request line is typed, and the nonce is never typed (the REPL saves every line it reads to `~/.mhsi`). Ctrl-C is sent only between the `@@RUN` line and the harness's result, and only once. A Ctrl-C that comes while the loop waits for a line is only the character 3 to it (MicroHs's `set_input_char` doesn't interrupt while `getraw` waits), and the loop drops it.
- A cancel that comes earlier waits, or needs no Ctrl-C: during the import it skips the harness altogether, and during the compile of the serve loop (once for each module, MicroHs's per-expression cost: 1 to 1.5 s on a laptop and up to 4 s on a loaded one) it is answered at once; the next run waits for that compile to end. Most imports end within a second or two, so a cancel during one costs the rest of it. But a compile can loop: MicroHs's instance resolution has no depth limit, so `instance C [[a]] => C [a]` never finishes, and nothing short of terminating the worker stops it (`real.cjs`, "a looping compile"). So a cancel during a compile that outlasts the client's grace (4 s in the UI) is a kill: the client terminates the worker, and the next run boots a new one and compiles again. The UI also terminates one at once when the compile has gone on, for a module the user has since edited, past its limit (`ui/src/supersede.rs`, through the client's `terminate`): twice the slowest of the last 4 compiles, and at least 3 s; until one of them has finished, 10 s. A terminated compile counts as one at least that slow, so on a slow machine each terminate raises the limit instead of killing every cold compile; but terminated compiles raise it to 10 s at most, so looping ones can't push it past the run timeout. Finished compiles aren't capped: a loop never finishes.
- An interrupt sent just before the harness finishes can still be pending when it returns or throws. The request then waits while `ex/cancel` holds `1`, still inside its catch, until the pending interrupt ends it; otherwise it could land in the loop's own code, or in the next request. Every way out of the request but that interrupt waits again (after the harness throws, and again if reporting what it threw throws), so it can't land in the `@@DONE` line or the loop (`real.cjs`, "a fault in the serve loop's own code"); and the request is masked outside its catches, so an interrupt still pending when a catch's handler ends (which unmasks, in MicroHs) lands in the next catch, not between them (`real.cjs`, "the serve loop's mask"). The worker writes `1` there just before it sends Ctrl-C, and JavaScript and the wasm share one thread, so the wait loops only when an interrupt is on its way.
- A cancel leaves the module compiled: Ctrl-C never reaches the import, so the next run with the same module skips the import, as any test-string edit does. (`real.cjs` checks this on the real build.)

A run is answered `cancelled` even if it finished first. The client terminates a worker whose cancel isn't answered within its grace (3 s by default).

## Recycling

MicroHs's REPL gets slower with every module it compiles (about 14 ms more per later edit on the test VM, from both the import and the compile of the serve loop after it), and `:clear` breaks it. Each compile leaves about 29,000 more live cells for every later GC to mark. A run that changes only the examples used to grow the REPL too, by about 3 ms a run, but that was the REPL's history file, which the worker now links to `/dev/null` (see `runtime/worker/repl-driver.js`); since then such runs cost the same from the first to the 500th (11.02M reductions each). So the client replaces a worker once it has compiled 20 modules (`recycle_after`), or as a backstop once it has answered 500 runs (`recycle_after_runs`), at its first moment with no run in flight and none waiting.

The new worker boots before the old one is terminated, and takes over only once it is `ready`; until then runs go to the old one. So a recycle costs no wait for a boot, but for a few seconds there are two workers and twice the memory. The site's worker and MicroHs build have hashed URLs, and a deploy deletes the old ones, so in a page left open across a deploy the new worker can't load: then the old one carries on, the client stops recycling it, and the UI says the site was updated and asks for a reload. A crash or a kill still needs a new worker at once, and the next run waits for its boot.

## Harness I/O, version 1

How the worker talks to the harness inside MicroHs (the engine adapter, `runtime/worker/engine-v1.js`). The harness is `Text.Parsec.Trace.Run.runExamples` from `parsec-traced`. A change to this I/O means a new adapter and `harnessVersion`, and nothing else in the runtime. (Version 0 was the Phase 0 spike's harness, without the trace; nothing speaks it now.)

Before each run the worker writes into MEMFS, in the REPL's working directory:

| File | Contents |
| --- | --- |
| `UserParser.hs` | The user's module |
| `Harness.hs` | The harness. Written before every run; the REPL compares files by MD5, so the same bytes are not compiled again |
| `Serve.hs` | The serve loop, the runtime's own (`SERVE` in `runtime/worker/runtime.js`), written the same way |
| `ex/n` | The number of examples |
| `ex/0`, `ex/1`, … | Each example, UTF-8 |
| `ex/limit` | `options.limit` (default 200) |
| `ex/cap` | `options.cap`, or empty for the harness's default (2000) |
| `ex/tokens` | `1` or `0` from `options.tokens`, or empty for the default (`0`) |
| `ex/nonce` | 16 random hex digits, new for every run. The harness empties the file once it has read it, before any user code runs, so user code that gets past the guard with IO can't read the nonce and print the markers itself |

Then, only when the source changed, it ends the last module's serve loop, types `import Harness` (and before the first module `import Serve`, once: Serve doesn't import Harness, so the REPL doesn't compile it again for each module), and then `Serve.serve Harness.main "<token>"`, which prints `@@READY<token>@@` and reads lines from the REPL's input itself (through MicroHs's `GETRAW`: Haskell's `stdin` is at its end in the web build). For each run the worker types one line, `r<token>`, which the loop reads and the REPL never sees, and then a marker line (`:delete p101-…`, below), which the loop skips, as it skips every line starting with `:`; the loop runs `Harness.main` between `@@RUN<token>@@` and `@@DONE<token>@@`; any other line ends the loop (the worker types an empty line, which the REPL ignores if the loop had ended). The REPL compiles every line it is given, about 1 to 3 s even for `Harness.main` alone, so a run with an already compiled module costs only the harness. If the loop has ended anyway, before the request or while it reads or runs it, the REPL reads the marker and echoes it, which nothing else prints; the worker then starts the loop again and repeats the request, once. If the loop doesn't print `@@READY`, what the REPL printed instead is a `runtime-error`, and the next run imports again. The worker finds the end of each command it types by typing a second line after it, `:delete p101-<16 random hex digits>`, new for every command: the REPL echoes it with its prompt and does nothing else (no definition starts with that text). Only a stdout line equal to the prompt and that marker ends the command, so nothing the user's code prints, which it cannot predict, can end it early. The harness prints one line, `@@BEGIN<nonce>@@<json>@@END<nonce>@@`, and escapes every `@` inside the JSON as `\u0040`, so no text the parser prints itself (`Debug.Trace`) can contain the markers. The JSON is the trace, version 1 of the contract in [build-plan.md](build-plan.md) (Rust types in `crates/trace-contract`); the adapter checks only its `version` field, and without parsing the document: the harness prints `version` first (`{"version":1,`), so the adapter reads the number from the head. Text that doesn't start that way is a `runtime-error` ("not a trace"), another number is one too ("JSON of another version"), and the client refuses a document that is malformed after its head when it decodes it. The UI's decode (`ui/src/trace.rs`, `decode_run`), which parses the document anyway, also checks that it has one row per test string the UI sent, in order, each with that string as its `input`; otherwise the run is a runtime error ("the harness printed rows that are not the test strings"). The worker doesn't check this: parsing the document there too cost as much as the decode. (The UI's strings never hold a lone surrogate, the one thing the worker changes in a test string before it writes it to `ex/`, so the strings it sent are the ones the harness read.) That check is there because the harness prints the examples one at a time, so a parser that got IO past the guard could print rows of its own between them, inside the genuine markers: an added or a replaced row is refused, and a real row folded into a field of another fails the same decode (no unknown or duplicate fields). This limits what a way past the guard can do; it doesn't make one harmless. A line with the begin marker and no end marker is a run the harness didn't finish. A parser that throws doesn't cause one (its example has status `exception`, and the harness goes on); only an interrupt or a crash stops the harness midway. A cancel is answered `cancelled` before the output is looked at, and a crash, a stack overflow included, ends the worker. Such a line is still a `runtime-error`, never a partial result.
