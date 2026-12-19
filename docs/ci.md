# CI

Every pull request runs `.github/workflows/ci.yml`. The one check to require on `main` is **ci-ok**: it fails when any other job failed or was cancelled. A job for a part of the repository that doesn't exist yet is skipped, and a skipped job counts as passed, so the same workflow gates `main` before and after the Phase 0 code lands.

Inside a job, every check runs even when an earlier one failed, so one run lists all the failures instead of one per push.

## Jobs

| Job | Runs when | Checks |
| --- | --- | --- |
| Lint | always | Repository hygiene (no file over 1 MiB, no binaries, no conflict markers, no CRLF, `.sh` files executable and nothing else); actionlint on the workflows; shellcheck on every script; ESLint and `tsc --checkJs --strict` on the JavaScript; Node unit tests under `spike/web/test`; markdownlint; relative links and `#anchors` in Markdown |
| Rust | `Cargo.toml` exists | rustfmt; clippy with warnings as errors, with and without features; extra lints on library code (truncating casts, since `usize` is 32 bits on wasm32, `dbg!`, `todo!`, printing, `mem::forget`, unsafe blocks without a `SAFETY:` comment); rustdoc with warnings as errors; cargo-deny; tests in debug, then in release with debug assertions and overflow checks; the wasm32 build of `parse-check` against its size budget |
| Haskell | any `.hs` file exists | hlint (every hint fails); GHC 9.4 `-Wall -Wcompat` and more, as errors, on every module GHC can compile: each grammar with the harness and the QuickCheck test for each of its generators, and the runaway programs |
| MicroHs | `spike/toolchain.env` exists | The web build from the pins; size budgets; the build is static files only; the native smoke test (mhs and GHC print the same JSON); the session tests in Node; headless Chrome: each grammar's output equals GHC's, 1k and 100k inputs parse, runaway programs are stopped and the next run works; QuickCheck of the browser build against GHC |
| App | a `Trunk.toml` exists | Exactly one app; `trunk build --release`; the bundle is static files only and fits its size budget |

All Rust builds use `--locked`, so a stale `Cargo.lock` fails. Rust is pinned to the version in `RUST_TOOLCHAIN` in the workflow; GHC, QuickCheck and hlint are the Ubuntu 24.04 packages, as in `spike/toolchain.env`.

## One static app, no server

The app is one client-side bundle with one deployment. CI holds that line in two places:

- `deny.toml` bans web-server crates (axum, actix-web, `leptos_axum`, `leptos_actix`, `server_fn` and others) and the `ssr` and `islands` features of Leptos, so server code can't enter the Rust build.
- `ci/check-static-bundle.sh` fails on anything in a built bundle that isn't a static web asset: executables, scripts, `_worker.js`, `functions/` and other folders that make a static host run code, or `server.*` files.

## Size budgets

`ci/budgets.env` holds the budgets, in bytes after brotli at quality 11. Raise one only on purpose, in the pull request that makes the bundle bigger, and say why there.

## QuickCheck

The property tests use random seeds, so each run tries new cases. A failure prints how to replay it: the differential test prints `Replay with: replay = Just (...)`, and the Rust `quickcheck` crate prints the failing input. Pull requests run 40 differential cases per grammar and the Rust properties at their default counts, twice (debug and release). The weekly run uses 300 differential cases per grammar and `QUICKCHECK_TESTS=20000` for Rust.

The plain `json` and `expr` generators and the `ints` grammar are left out of CI on purpose: they show the known MicroHs differences (Double rounding, 32-bit `Int`), issue #17. Add them back when that is fixed.

## Caches and cost

The repository is private, so runs use the account's Actions minutes. Only `main` writes caches; pull requests read them.

- The MicroHs job caches native `mhs` with its packages and the finished web build (about 15 MB), keyed on the pins and the build scripts. On a hit it skips the toolchain and the build. On a miss it rebuilds both from the pins (about 4 minutes).
- Chrome for Testing is cached by version.
- Rust builds are cached with `Swatinem/rust-cache`.

Every Sunday, and on request (Actions, CI, Run workflow, with "deep"), the workflow builds MicroHs fresh with no caches and runs many more QuickCheck cases.

On GitHub's runners in December 2026, in billed minutes (each job is rounded up to a whole minute). The first two rows were measured; the last two are estimates from the measured steps:

| Run | Wall time | Billed minutes |
| --- | --- | --- |
| Pull request that only touches docs or CI (today's `main`) | under 1 minute | about 3 |
| Pull request with the Phase 0 code, no caches yet | about 9 minutes | about 18 |
| Same, once `main` has written the caches | about 6 minutes | about 13 |
| Weekly deep run | about 35 minutes | about 45 |

To stop the weekly run, delete the `schedule:` lines in the workflow.

## Supply chain

Every action is pinned to a full commit hash. The CI's own tools (actionlint, lychee, cargo-deny, trunk) are downloaded at pinned versions and checked against their sha256 in `ci/install-tools.sh`; the JavaScript tools are pinned in `ci/js/package-lock.json`. The workflow's token can only read the repository.

## Running the checks locally

```sh
ci/install-tools.sh actionlint lychee cargo-deny   # into ~/.local/bin
npm ci --prefix ci/js
ci/check-repo.sh
actionlint
shellcheck $(git ls-files '*.sh')
npx --prefix ci/js eslint --max-warnings 0 -c ci/js/eslint.config.mjs $(git ls-files '*.js' '*.cjs' '*.mjs')
npx --prefix ci/js tsc -p ci/js/tsconfig.json
npx --prefix ci/js markdownlint-cli2 --config ci/js/.markdownlint-cli2.jsonc
cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo deny --all-features --locked check
ci/haskell-check.sh                                 # needs ghc, QuickCheck and hlint
```

The MicroHs job's steps are the commands in `spike/README.md`, plus `node ci/check-browser.cjs` on the benchmark output.
