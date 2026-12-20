# Runtime

The browser runtime (Phase 2): the worker that owns one MicroHs instance, and
its protocol. The plan is `docs/phase2-plan.md`; the protocol reference is
`docs/runtime-protocol.md`. The worker client is Rust, in
`crates/worker-client`.

| Path | What it is |
| --- | --- |
| `protocol/fixtures/` | One example of every protocol message, valid, invalid and from another version; read by the JS and the Rust tests |
| `worker/worker.js` | The Web Worker: `init` handshake, message loop, crash detection |
| `worker/runtime.js` | One MicroHs instance's runs: guard, files, compile, harness, cancel |
| `worker/repl-driver.js` | Types commands into the MicroHs REPL and reads what it prints |
| `worker/diagnostics.js` | MicroHs compile errors as `{ line, column, message }` |
| `worker/guard.js` | Refuses modules that could reach stdin or the FFI |
| `worker/engine-v0.js` | Harness I/O version 0: the files a run writes, and its marked result |
| `worker/protocol.js` | Protocol v1 checks, shared by the worker and the tests |
| `node/host.cjs` | Boots the web build in Node with the same runtime code |
| `test/*.test.cjs` | Node unit tests against a fake REPL, no wasm needed: `node --test runtime/test/*.test.cjs` |
| `test/real/real.cjs` | The runtime on the real web build: `node runtime/test/real/real.cjs BUILD_DIR [SMOKE_DIR]` |
