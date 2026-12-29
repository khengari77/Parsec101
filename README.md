# Parsec101

A playground for Haskell's `Text.Parsec`, in the spirit of regex101. Paste a parser and some test strings, and see what matched, a tree of named spans, and why a failure happened.

**Try it: <https://parsec101.khengari77.workers.dev/>**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshot-dark.png">
  <img src="docs/images/screenshot-light.png" alt="Parsec101 running the JSON example: the grammar editor in the middle, the test string with its matched spans highlighted below it, and the span tree on the right.">
</picture>

Everything runs in your browser. [MicroHs](https://github.com/augustss/MicroHs), Lennart Augustsson's small Haskell compiler, is compiled to WebAssembly and runs in a Web Worker. It compiles your code there and runs it against a fork of [parsec](https://github.com/haskell/parsec) that records a trace. There is no server: your code and test strings stay in the page unless you share a link.

## What it does

- **Ordinary Parsec code.** Write a module with a `parser`, importing `Text.Parsec` as usual. The names in the span tree come from the labels you already give with `<?>`.
- **Several test strings at once**, each marked as parsed or failed, with an optional expected result.
- **Match view:** spans highlighted in the test string, a span tree, and the parsed value.
- **Error view:** where the parse failed, what was expected there, which alternatives were tried, and where `try` rewound or a consumed branch committed.
- **Debugger:** step through every labelled attempt, forwards and backwards.
- **Explanation:** the same run told in sentences.
- **Share links** that hold the whole grammar and its test strings in the URL fragment, and an export to a standalone `.hs` file for GHC.
- **Seven example grammars**, a quick reference, and your own named grammars, kept in the browser's local storage.

A small parser to paste in:

```haskell
module UserParser (parser) where

import Text.Parsec

number :: Parsec String () Int
number = read <$> many1 digit <?> "number"

parser :: Parsec String () [Int]
parser = number `sepBy1` char ',' <* eof
```

## Limits

- `Int` is 32 bits, as on GHC's own wasm32 backend. Use `Integer` for bigger numbers.
- Parsers run over `String`, and only pure code is accepted. Imports come from a fixed list: Parsec's modules, the Prelude and the pure parts of base. `Data.Map`, `Data.Text` and mtl are not on it yet.
- A code edit has to be compiled, which takes a second or more, and longer on a slow laptop. Changing only a test string is much faster.
- A tab uses about 450 MB of memory while the runtime is loaded. The first visit downloads about 3 MB.
- The app is tested in Chrome. In Firefox only the runtime is tested, not the whole page. Safari is untested.
- A test string holds at most 16 KiB, and its line breaks are always `\n`.

## Status

It works and is usable, but it is young. The parsec fork, the browser runtime, the editors, the match, error and debugger views, and share links are built. Still to do: a content security policy, offline use, testing the whole app in Firefox and Safari, and faster code edits. The [roadmap](docs/roadmap.md) has the details.

## Build and run it locally

You need Linux on x86-64, with git, gcc, make, curl, python3, brotli, Node 22 and rustup. The first build also downloads the emscripten SDK.

```sh
# 1. MicroHs, its packages and the emscripten SDK, at pinned versions.
#    This installs MicroHs into ~/.mcabal.
spike/scripts/setup-native.sh ~/p101-deps

# 2. MicroHs, with the parsec fork inside, as WebAssembly
spike/scripts/build-web.sh ~/p101-deps ~/p101-build parsec 512MB

# 3. trunk and wasm-bindgen, at pinned versions
ci/install-tools.sh trunk wasm-bindgen --dir ~/.local/bin
rustup target add wasm32-unknown-unknown

# 4. The app, on http://127.0.0.1:8101/
EMSDK=~/p101-deps/emsdk P101_BUILD_DIR=~/p101-build/parsec P101_TOOLS=~/.local/bin ui/scripts/dev.sh
```

To work on the interface alone, skip steps 1 and 2 and open `http://127.0.0.1:8101/?fixture=json`, which shows a recorded run.

The Rust tests run with `cargo test --workspace --all-features --release --locked`. [docs/ci.md](docs/ci.md) lists every other check and how to run it.

## Where things are

| Path | What it is |
| --- | --- |
| [`ui/`](ui/README.md) | The app: Rust with Leptos, and CodeMirror for the editors |
| [`runtime/`](runtime/README.md) | The Web Worker that owns MicroHs, and its tests |
| [`parsec-traced/`](parsec-traced/FORK.md) | The fork of parsec 3.1.18.0 that records the trace |
| `crates/` | Rust libraries: the worker client, the trace format, the edit timing and the parse check |
| [`spike/`](spike/README.md) | The feasibility study. The app still uses its toolchain pins, build scripts and example grammars |
| `docs/` | [Build plan](docs/build-plan.md), [roadmap](docs/roadmap.md), [runtime protocol](docs/runtime-protocol.md), [interface](docs/interface.md), [edit timing](docs/edit-timing.md), [CI](docs/ci.md) |

## Credits

Parsec101 stands on [MicroHs](https://github.com/augustss/MicroHs) by Lennart Augustsson and [parsec](https://github.com/haskell/parsec) by Daan Leijen, Paolo Martini, Antoine Latter and its other contributors. The idea of the interface comes from [regex101](https://regex101.com/); Parsec101 is not affiliated with it.

## Licence

This repository's own code is licensed under either of

- the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), or
- the MIT licence ([LICENSE-MIT](LICENSE-MIT)),

at your option. Unless you state otherwise, any contribution you submit for inclusion is dual-licensed in the same way, without any additional terms.

The fork of parsec in `parsec-traced/` stays under parsec's BSD-2-Clause licence. The app bundles MicroHs (Apache-2.0), parts of emscripten, the Hackage packages ghc-compat, transformers and mtl, parsec (BSD-2-Clause), CodeMirror (MIT) and the Rust crates of its wasm. The site ships their licence texts in `THIRD_PARTY_NOTICES.txt`, linked as "Licences" in the status bar. The CodeMirror bundle committed here has its licence texts beside it, in [`ui/js/dist/LICENSES.txt`](ui/js/dist/LICENSES.txt).
