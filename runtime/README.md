# Runtime

The browser runtime (Phase 2): the worker that owns one MicroHs instance, and
its protocol. The plan is `docs/phase2-plan.md`; the protocol reference is
`docs/runtime-protocol.md`. The worker client is Rust, in
`crates/worker-client`.

| Path | What it is |
| --- | --- |
| `protocol/fixtures/` | One example of every protocol message, valid, invalid and from another version; read by the JS and the Rust tests |
| `worker/protocol.js` | Protocol v1 checks, shared by the worker and the tests |
| `test/*.test.cjs` | Node unit tests, no wasm needed: `node --test runtime/test/*.test.cjs` |
