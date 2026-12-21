# Parsec101

A regex101-style playground for Haskell's `Text.Parsec`: paste a parser and some test strings, and see what matched, a tree of named spans, and why a failure happened. Everything runs in the browser. MicroHs, compiled to WebAssembly, compiles and runs the user's code in a Web Worker against a traced fork of parsec.

Licence: `MIT OR Apache-2.0` for this repository's own code; parsec-traced and the bundled third-party components keep their own (see [Licence](#licence)).

Status: Phase 0 (feasibility) is done, Phase 1 (the traced parsec engine) is built, and Phase 2 (the browser runtime) is merged. The UI (Phase 3, with a first cut of Phase 4) is built as an MVP and not yet checked against its gates; see the roadmap.

- [Build plan](docs/build-plan.md): goals, architecture, trace contract, interface, risks.
- [Roadmap](docs/roadmap.md): phases, exit gates, status, order of work and open decisions. Progress is tracked in issue #21.
- [Edit timing](docs/edit-timing.md): when an edit starts a run, and what stays on screen meanwhile. Code in `crates/` (`cargo test --release`).

## Licence

This repository's own code is licensed under either of

- the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), or
- the MIT licence ([LICENSE-MIT](LICENSE-MIT)),

at your option. Unless you state otherwise, any contribution you submit for inclusion is dual-licensed in the same way, without any additional terms.

The traced fork of parsec (`parsec-traced/`, from Phase 1) stays under parsec's BSD-2-Clause licence. The app bundles MicroHs (Apache-2.0), parts of emscripten, the Hackage packages ghc-compat, transformers and mtl, parsec (BSD-2-Clause), CodeMirror (MIT) and the Rust crates of its wasm. The site ships their licence texts in `THIRD_PARTY_NOTICES.txt`, linked as "Licences" in the status bar; `ui/scripts/third-party-notices.cjs` writes it.
