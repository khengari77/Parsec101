# Parsec101 UI

The browser app. It uses Leptos 0.8 with client-side rendering, CodeMirror 6, and the MicroHs worker from `runtime/`. Trunk builds it. Who owns which file, and the shared state, are in `CONTRACT.md`.

## Setup (once)

```sh
# trunk 0.22.2 and wasm-bindgen 0.2.130, pinned and checksum-verified
ci/install-tools.sh trunk wasm-bindgen --dir ~/p101-throwaway/bin
rustup target add wasm32-unknown-unknown
npm ci --prefix ui/js            # CodeMirror and esbuild, exact versions
# The MicroHs web build that the worker loads (see spike/scripts/build-web.sh)
spike/scripts/build-web.sh ...   # or reuse ~/p101-throwaway/build/parsec
```

Trunk uses a `wasm-bindgen` from `PATH` when its version matches `Trunk.toml`. Otherwise it downloads the matching one itself.

## Develop

```sh
ui/scripts/dev.sh                     # trunk serve on http://127.0.0.1:8101/, live reload
```

- `http://127.0.0.1:8101/` boots the worker and runs the JSON grammar. The status line in the header shows the result. "Raw answer" shows the answer's JSON; it keeps a run's trace only while it is open.
- `http://127.0.0.1:8101/?fixture=json` loads `parsec-traced/golden/json.json`, with that grammar's source and examples, and never starts the worker. The names are `json`, `date`, `expr`, `ints`, `choice`, `capped`, `unicode` and `throws`. Every panel must work in this mode.

`dev.sh` sets these variables, each with a default for this machine:

| Variable | Default | What it is |
| --- | --- | --- |
| `P101_BUILD_DIR` | `~/p101-throwaway/build/parsec` | The MicroHs web build: `mhs-embed.js` and `mhs-embed.wasm` |
| `P101_TOOLS` | `~/p101-throwaway/bin` | Where trunk and wasm-bindgen are |
| `CARGO_TARGET_DIR` | `~/p101-throwaway/cargo-target-ui` | Cargo's output |
| `CARGO_BUILD_JOBS` | `2` | The machine is shared |
| `PORT` | `8101` | The dev server's port |

Without the MicroHs build the site still builds and `?fixture=` still works. Only real runs fail.

To run trunk by hand, from `ui/`:

```sh
P101_BUILD_DIR=~/p101-throwaway/build/parsec trunk serve --port 8101
```

## Release build

```sh
ui/scripts/dev.sh build --release                       # into ui/dist/
ui/scripts/dev.sh build --release --public-url /parsec101/   # for a sub-path (GitHub Pages)
```

`ui/dist/` is a static site: serve it with any file server. It holds the MicroHs build (about 3 MB), the worker scripts and the fixtures. trunk 0.22 leaves its build lock `.trunk-lock` in it: delete that before you upload the site.

### Local demo

```sh
ui/scripts/demo.sh                                   # build, then serve on http://127.0.0.1:8102/
P101_PUBLIC_URL=/parsec101/ ui/scripts/demo.sh       # the same under a sub-path, as on GitHub Pages
```

`demo.sh` builds the release site into `~/p101-throwaway/demo` (`P101_DEMO_DIR`) and serves it with `python3 -m http.server`, so you see what a static host serves. By hand, it is the release build above and then any file server, for example `python3 -m http.server --bind 127.0.0.1 --directory ui/dist 8102`.

### Deploy

`.github/workflows/deploy.yml`, run by hand, builds the site for `/`, smoke-tests it and keeps it as the workflow artifact `parsec101-site`. It deploys it to Cloudflare or CranL if the repository variable `P101_HOST` names one, and to GitHub Pages (built for `/<repository name>/`) if `P101_PAGES` is `true`; see [docs/deploy.md](../docs/deploy.md). The site's `_headers` (from `ui/scripts/site-headers.cjs`) has its cache rules.

## How the site is put together

| In the site | From | By |
| --- | --- | --- |
| `index.html`, `ui-<hash>.js`, `ui-<hash>_bg.wasm`, `base-<hash>.css`, `theme-<hash>.css`, `logo-<hash>.svg` | `ui/src/`, `ui/style/`, `ui/design/` | trunk (cargo, then wasm-bindgen), then `ui/scripts/hash-assets.cjs` (run by `stage-build.sh`) renames each by the sha256 of its content |
| `p101-codemirror-<hash>.js` | `ui/js/codemirror.js` and CodeMirror | `ui/js/build.mjs` (esbuild, trunk's `pre_build` hook), then wasm-bindgen puts it in `snippets/<crate id>/`, a path that doesn't change with the content, so `hash-assets.cjs` moves it to a hashed name and points the glue at it |
| `worker/<hash>/*.js` | `runtime/worker/` | `ui/scripts/stage-build.sh` (`post_build` hook) |
| `build/<hash>/mhs-embed.{js,wasm}` | `$P101_BUILD_DIR` | the same |
| `build/Harness.<hash>.hs.txt` | `spike/hs/Harness.hs` | the same |
| `build/parse-check.<hash>.wasm` | `crates/parse-check` | the same, with `crates/parse-check/build-wasm.sh` (needs a clang for wasm32; `dev.sh` uses emsdk's when there is no `clang` on `PATH`) |
| `fixtures/golden/<name>.json` | `parsec-traced/golden/*.json` | the same |
| `fixtures/grammars/<name>/` | `spike/grammars/`, `parsec-traced/golden/grammars/` | the same; `UserParser.hs` gets a `.txt` suffix, and `cap` and `tokens` become `options.json` |
| `style/` | `ui/style/` (agent A), linked from `index.html` | the same |
| `THIRD_PARTY_NOTICES.txt` | `cargo metadata` and the crates' licence files, `ui/notices/`, `parsec-traced/LICENSE`, `ui/js/node_modules` | `ui/scripts/third-party-notices.cjs`, run by `stage-build.sh` |

`<hash>` is a hash of the content, so a deploy that changes the worker, the MicroHs build, the harness or the parse check serves it at a new URL, and a browser never pairs a page with one it cached from another deploy. `stage-build.sh` writes the four URLs into `index.html` as `<meta name="p101-worker">`, `p101-build`, `p101-harness` and `p101-parse-check`, and the app reads them there. The app loads the parse check after the worker's first answer, for the pause after a code edit (`docs/edit-timing.md`). `ci/check-asset-urls.cjs` checks a staged site: the hashes match the content and there are no unhashed copies.

Every file is copied, never linked, and has an extension a static host serves. CI's App job runs `ci/check-static-bundle.sh` on the release dist: it refuses symlinks, executables, other file types (`.hs`, no extension), more than 6,000,000 bytes after brotli, and a site whose `THIRD_PARTY_NOTICES.txt` is missing or doesn't list every third-party component (`third-party-notices.cjs --check` recomputes the list from `Cargo.lock`, `spike/toolchain.env` and `ui/js/package-lock.json`).

The notices need `ui/js/node_modules` (`npm ci --prefix ui/js`, which `dev.sh` runs) for the npm packages' licence texts; without it the site builds with no notices and the check fails. The texts of MicroHs, emscripten's parts (its JS glue, musl, compiler-rt) and the Hackage packages are copied into `ui/notices/`, because CI's cached MicroHs build doesn't keep their sources. Each file is named after its pin in `spike/toolchain.env`, so a pin bump fails the build until the new text is copied in, for example `cp $DEPS/MicroHs/LICENSE ui/notices/MicroHs-<commit>.txt`.

The release dist needs the MicroHs build. CI's App job gets it from the MicroHs job's cache, or builds it from the pins (`.github/actions/microhs-web`), and points `P101_BUILD_DIR` at it. Without it `stage-build.sh` warns, the site still loads, and fixture mode works, but no real runs.

The CodeMirror bundle `ui/js/dist/p101-codemirror.js` is committed. That way `cargo check` and `cargo clippy` work without npm. After you change `ui/js/codemirror.js`, run `node ui/js/build.mjs` and commit the bundle. Trunk does this on every build anyway, and it rewrites the file only when the bundle changes. Without `ui/js/node_modules`, as in CI, `build.mjs` keeps the committed bundle.

## Checks

```sh
cargo fmt -p ui
cargo clippy -p ui --target wasm32-unknown-unknown -- -D warnings
cargo test -p ui                  # native: derive.rs and bridge/marks.rs, the pure parts
```

The smoke test CI runs, `ui/e2e/smoke.cjs`, serves a built site itself and drives Chrome. With the real worker it checks that the default grammar runs and marks the test string, that a new test string reruns it, that a syntax error shows a diagnostic and undo clears it, that a span mark's hover card shows, and that a Share link restores the source and test string in a fresh page. It also renders every fixture with no worker, and fails on any page error, console error or failed request:

```sh
ui/scripts/dev.sh build --release --dist ~/p101-throwaway/dist
npm ci --prefix ui/e2e            # Playwright 1.63.0
node ui/e2e/smoke.cjs ~/p101-throwaway/dist /path/to/chrome [--base /sub/path/] [--only worker|fixtures] [--shots DIR]
```

The whole test takes about a minute and a half on a 0.9 GHz laptop; its timeouts (4 minutes to boot, 2 a run) leave room for slower ones. `--shots` saves a screenshot of each failed check.

The worker uses the default heap (32M cells, about 448 MiB of wasm memory). The run timeout is 20 s (`RUN_TIMEOUT_MS` in `runtime.rs`), not worker-client's default 5 s, because a run's time includes its compile.

On a native target the crate is only `derive` and `bridge::marks`, so the workspace's native checks never compile Leptos. Keep `derive.rs` free of Leptos and web-sys for this reason.

## The editor bridge

- `bridge::codemirror::CodeEditor` is a component bound to signals. `text` goes both ways. `marks`, `diagnostics`, `caret`, `selection` and `read_only` go one way:

  ```rust
  <CodeEditor text=state.source language=Language::Haskell diagnostics=diags label="Parser source" />
  ```

- `bridge::codemirror::Editor` is the same editor without signals.
- `bridge::marks::{Mark, EditorDiagnostic}` hold the data. Offsets are in UTF-16 units. Convert trace offsets, which count code points, with `derive::cp_to_utf16`. `EditorDiagnostic::at_line` takes MicroHs's line and column, with the column in code points, and the JS bridge converts it.
- A mark is `{ from, to, class, attrs }`. Use `Mark::new(from, to, "p101-span").attr("data-depth", "2")`.
- The caret marker is `<span class="p101-caret">`.
- Lines take their direction from their first strong character, so Arabic test strings show right to left.

## Adding a panel

1. Create `ui/src/panels/<name>.rs`, with a `#[component] pub fn <Name>Panel()` that reads `crate::state::use_app_state()`.
2. Add `pub mod <name>;` to `ui/src/panels/mod.rs`. That is one line, and the integrator settles conflicts there.
3. Put it on the page in `ui/src/layout.rs` (agent B), or ask B to.
4. Use only the class names in `CONTRACT.md` ("Styling") and no inline colours.

## Versions

| What | Version |
| --- | --- |
| leptos (`csr`) | =0.8.23 |
| wasm-bindgen (crate and CLI) | =0.2.130 |
| trunk | 0.22.2 |
| @codemirror/state, view, commands, language, lint, search, autocomplete, legacy-modes | exact, in `ui/js/package.json` |
| esbuild | exact, in `ui/js/package.json` |
