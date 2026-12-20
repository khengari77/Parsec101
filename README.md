# Parsec101

A regex101-style playground for Haskell's `Text.Parsec`: paste a parser and some test strings, and see what matched, a tree of named spans, and why a failure happened. Everything runs in the browser. MicroHs, compiled to WebAssembly, compiles and runs the user's code in a Web Worker against a traced fork of parsec.

Status: planning. Nothing is built yet.

- [Build plan](docs/build-plan.md): goals, architecture, trace contract, interface, risks.
- [Roadmap](docs/roadmap.md): phases, exit gates, the Phase 0 spike and its latency budget, and open decisions.
- [Edit timing](docs/edit-timing.md): when an edit starts a run, and what stays on screen meanwhile. Code in `crates/` (`cargo test --release`).

Licence: not chosen yet (see the open decisions in the roadmap).
