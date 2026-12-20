# Runtime protocol

The messages between the worker client (main thread, `crates/worker-client`) and the runtime worker (`runtime/worker/`), and the files the worker exchanges with the harness inside MicroHs. Version 1. The plan behind it is `docs/phase2-plan.md`.

`runtime/protocol/fixtures/` holds one example of every message. The JavaScript checks (`runtime/worker/protocol.js`) and the Rust types (`crates/worker-client/src/protocol.rs`) are both tested against it, so a change to one side that the other doesn't follow fails a test. Change a message here, in the fixtures, and on both sides, in the same commit.

## Rules

- Every message is one JSON object with `"protocol": 1` and a `type`.
- A message with another `protocol` number is a **version mismatch**, reported as such (a `crash` of kind `protocol`), never retried. Worker and client ship in the same static bundle, so this only happens with a stale cache.
- Fields a side doesn't know are ignored, so fields can be added within version 1. Removing a field, renaming one, or changing what one means needs version 2.
- **Exactly one answer per run.** Every `run` the client sends ends in one `result` from the worker, or in a `timeout` or `crash` that the client reports itself. A message for a run that already has its answer is dropped.
- Run ids are positive and increase for the life of the client, across workers.

## Main thread to worker

| `type` | Fields | Meaning |
| --- | --- | --- |
| `init` | `heap` (string, `+RTS -H` syntax: `32M`), `engine` (`id`, `buildUrl`, `harnessUrl`, `harnessVersion`) | Sent once, first. The worker loads MicroHs only after it. |
| `run` | `runId`, `source`, `examples` (list of strings), `options` (object, optional) | Compile the source if it changed since the last good compile, then run the harness on the examples. `options` goes to the engine: `limit` (characters of each `show`n value to keep, 0 for all, default 200) now; Phase 1 adds its own. |
| `cancel` | `runId` | Stop that run if it is still going. Ignored for any other run. |

## Worker to main thread

| `type` | Fields | Meaning |
| --- | --- | --- |
| `ready` | `bootMs`, `engine` (`id`, `harnessVersion`), `heap`, `memoryBytes` | Booted and takes runs. `memoryBytes` is the wasm memory's size. |
| `compiled` | `runId`, `ok` | Compiling ended. Not sent when only the examples changed (the module isn't recompiled then). |
| `result` | `runId`, `phase`, the phase's fields, `timings` | The run's answer. |
| `crash` | `kind`, `reason` | The runtime is gone. The client terminates and replaces this worker. |

### Result phases

| `phase` | Fields | When |
| --- | --- | --- |
| `run` | `json` | The harness ran. `json` is its document as a string; the runtime only checks that it parses. |
| `compile` | `diagnostics`, `output` | The module didn't compile. |
| `runtime-error` | `message`, `output` | The parser threw (`error`, `undefined`, `head []`) while the harness ran. |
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

## Harness I/O, version 0

How the worker talks to the harness inside MicroHs (the engine adapter, `runtime/worker/engine-v0.js`). Phase 1's harness can keep this or change it; a change means a new adapter and `harnessVersion`, and nothing else in the runtime.

Before each run the worker writes into MEMFS, in the REPL's working directory:

| File | Contents |
| --- | --- |
| `UserParser.hs` | The user's module |
| `Harness.hs` | The harness, once per worker |
| `ex/n` | The number of examples |
| `ex/0`, `ex/1`, … | Each example, UTF-8 |
| `ex/limit` | `options.limit` (default 200) |
| `ex/nonce` | 16 random hex digits, new for every run |

Then it types `import Harness` (only when the source changed) and `Harness.main`. The harness prints one line, `@@BEGIN<nonce>@@<json>@@END<nonce>@@`, and escapes every `@` inside the JSON as `\u0040`, so no text the parser prints itself (`Debug.Trace`) can pass for the result. The JSON is an object with a `version` field. A line with the begin marker and no end marker means the parser threw while the harness printed: that is a `runtime-error`, never a partial result.
