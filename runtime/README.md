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
| `worker/guard.js` | Refuses modules that could reach stdin, the FFI or the runtime's files: lexes them as MicroHs does and allows imports only from a list |
| `worker/crash.js` | What a crash is, from a stderr line or a JavaScript error; shared with `node/host.cjs` |
| `worker/engine-v1.js` | Harness I/O version 1 (the trace): the files a run writes, and its marked result |
| `worker/protocol.js` | Protocol v1 checks, shared by the worker and the tests |
| `node/host.cjs` | Boots the web build in Node with the same runtime code |
| `test/*.test.cjs` | Node unit tests against a fake REPL, no wasm needed: `node --test runtime/test/*.test.cjs` |
| `test/real/real.cjs` | The runtime on the real web build: `node runtime/test/real/real.cjs BUILD_DIR [SMOKE_DIR]` |
| `e2e/make-site.sh` | Lays out the browser test site: worker, web build, harness, the Rust client through wasm-bindgen |
| `e2e/e2e.cjs`, `e2e/page.mjs` | The Phase 2 exit gate in headless Chrome or Firefox through Playwright |

## Running the browser gate

```sh
spike/scripts/smoke-native.sh /tmp/smoke                       # GHC's JSON for each grammar
ci/install-tools.sh wasm-bindgen                               # the pinned CLI
runtime/e2e/make-site.sh ~/p101-build/parsec /tmp/runtime-site # a new directory
npm ci --prefix runtime/e2e
node runtime/e2e/e2e.cjs /tmp/runtime-site /tmp/smoke chromium /path/to/chrome
npx --prefix runtime/e2e playwright install firefox
node runtime/e2e/e2e.cjs /tmp/runtime-site /tmp/smoke firefox
```

CI runs both browsers in the MicroHs job, after the Node tests of the
runtime (`test/real/real.cjs`) and the QuickCheck comparison with GHC, whose
oracle (`spike/web/oracle.cjs`) now runs this runtime and cancels one case in
five partway.
