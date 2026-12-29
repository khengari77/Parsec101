# CI

Every pull request runs `.github/workflows/ci.yml`. The one check that gates `main` is **ci-ok**: it fails when any other job failed or was cancelled. GitHub doesn't require ci-ok here, because branch rules need a public repository or a paid plan: the gate is a rule we keep, never merge a pull request whose ci-ok is red. Make ci-ok a required check once the repository has rules. A job for a part of the repository that doesn't exist yet is skipped, and a skipped job counts as passed, so the same workflow gates `main` before and after the Phase 0 code lands.

Inside a job, every check runs even when an earlier one failed, so one run lists all the failures instead of one per push.

## Parts, and why a job can't be skipped by accident

`ci/detect.sh` decides which parts exist, and `ci/required-parts` lists the parts that must exist:

| Part | Present when | Job |
| --- | --- | --- |
| `rust` | any `Cargo.toml` | Rust |
| `haskell` | any `.hs` file | Haskell |
| `microhs` | `spike/toolchain.env` | MicroHs |
| `nodetests` | any `*.test.cjs` or `*.test.mjs` | Node unit tests in Lint |
| `app` | a `Trunk.toml` | App |

`detect.sh` fails, and with it `ci-ok`, when a listed part is missing, when a part exists but isn't listed, or when git itself fails. So a pull request that adds a part adds its line in the same change, and one that moves or deletes a marker file (say `spike/toolchain.env`) fails instead of quietly skipping that part's job. Removing a part on purpose means removing its line, which shows in the diff. In the Rust job, `ci/check-workspace.sh` also fails when a `Cargo.toml` isn't in the root workspace, so a crate in its own folder can't escape clippy, the tests and cargo-deny.

## Jobs

| Job | Checks |
| --- | --- |
| Lint | Repository hygiene (no symlinks or submodules, no file over 1 MiB, no binaries judged by NUL bytes or invalid UTF-8, no conflict markers, no CRLF, `.sh` files executable and nothing else, no pipe into `grep -q` or `grep -m` in a script with `pipefail`, checked one line at a time); actionlint on the workflows; shellcheck on every script; ESLint on the JavaScript, and `tsc --checkJs` (strict, except that implicit `any` is allowed) on that of `spike/`, `runtime/` and the e2e tests (not the CodeMirror bridge or its build script, whose packages this job doesn't install); Node unit tests; markdownlint; relative links and `#anchors` in Markdown |
| Rust | Every `Cargo.toml` in the root workspace; rustfmt; clippy with warnings as errors, with and without features; extra lints on library code (truncating casts, since `usize` is 32 bits on wasm32, `dbg!`, `todo!`, printing, `mem::forget`, unsafe blocks without a `SAFETY:` comment); rustdoc with warnings as errors; cargo-deny; tests in release with debug assertions and overflow checks; the wasm32 build of `parse-check` against its size budget |
| Haskell | builds `parsec-traced/` and runs its upstream test suites (tasty); then hlint (every hint fails) and GHC 9.4 `-Wall -Wcompat` and more, as errors, as Haskell2010 (the modules must also build under MicroHs), against `parsec-traced/`, on every module GHC can compile |
| MicroHs | The web build from the pins; the guard's lexer port still matches the pinned MicroHs (see "The guard's lexer port"); size budgets; the build is static files only; the native smoke test (mhs and GHC print the same JSON); the session tests in Node; headless Chrome: each grammar's output equals GHC's, 1k and 100k inputs parse, the four runaway programs are stopped and the next run works; QuickCheck of the browser build against GHC |
| App | Exactly one app; the committed CodeMirror bundle is what `ui/js/build.mjs` builds from its source; the editor's suggestion tables are what their script makes (see below); `trunk build --release --locked` with the MicroHs web build staged in (the job fails if `mhs-embed.js` or `.wasm` is missing); `ci/check-asset-urls.cjs`: the worker, the MicroHs build, the harness and the parse check are served at URLs with a hash of their content in them, as `index.html` names them, and nowhere else; the bundle is static files only and fits its size budget; clippy for wasm32, where the app builds; the smoke test `ui/e2e/smoke.cjs` in headless Chrome: with the real worker, the default grammar runs and marks the test string, a new test string reruns it, a syntax error gives a diagnostic and undoing it clears that, the syntax error's run waits the parse check's 1.5 s and the undo's starts within 650 ms, a span mark's hover card shows, and a Share link restores the source and test string in a fresh page; every fixture renders with no worker; no page errors, console errors or failed requests; `ui/e2e/drafts.cjs`: the saved draft survives a gallery click, a share link and a reload, and one that doesn't decode is kept; `ui/e2e/new-grammar.cjs`: "New grammar" turns into a name field (Esc cancels, a bad name says why), a new grammar's starter runs, its edits come back after another grammar and a reload, remove asks first, a stored list that doesn't read is kept, and the "Saved in this browser only" note shows; `ui/e2e/complete.cjs`: the grammar editor's suggestions (`man` offers Parsec's `many` with its type and doc, Enter and Tab take a name, the grammar's own names come with their signatures, `P.` after `import qualified Text.Parsec as P` offers Parsec's names, nothing opens in a comment, Esc closes the list and stops there, Tab with no list indents, Ctrl+Enter still runs and inserts nothing, and at 390x844 the list and its panel are on screen) |

All Rust builds use `--locked`, so a stale `Cargo.lock` fails. Rust is pinned to `RUST_TOOLCHAIN` and Node to `NODE_VERSION` in the workflow; GHC, QuickCheck and hlint are the Ubuntu 24.04 packages (GHC 9.4.7), as in `spike/toolchain.env`.

## One static app, no server

The app is one client-side bundle with one deployment. CI holds that line in two places:

- `deny.toml` bans web-server crates (axum, actix-web, `leptos_axum`, `leptos_actix`, `tiny_http` and others), the server features of Leptos (`ssr`, `islands`), of `server_fn` and `leptos_server` (which Leptos always pulls in), and the server features of `hyper` and `hyper-util`. A minimal Leptos 0.8 app with the `csr` feature passes; the same app with `ssr` fails.
- `ci/check-static-bundle.sh` fails on anything in a built bundle that isn't a static web asset: executables, scripts, `_worker.js`, `functions/` and other folders that make a static host run code, or `server.*` files. On a site (a bundle with an `index.html`) it also fails if `THIRD_PARTY_NOTICES.txt` is missing or leaves out a third-party component: every Rust crate in the wasm's dependency graph, MicroHs and emscripten's parts, each Hackage package, parsec, and each npm package in the CodeMirror bundle (`ui/scripts/third-party-notices.cjs --check`).

cargo-deny checks licences, bans and sources on every pull request. It checks RustSec advisories on `main` and in the weekly run only, so a pull request can't go red on an advisory published that day.

## Size budgets

`ci/budgets.env` holds the budgets, in bytes after brotli at quality 11. Raise one only on purpose, in the pull request that makes the bundle bigger, and say why there.

## QuickCheck

Pull requests and pushes use a fixed seed (`P101_QC_SEED` in the workflow), so a result never changes on a re-run and an unrelated pull request can't turn red by chance. The weekly run uses random seeds and multiplies every property's case count by `P101_QC_SCALE` (5). The differential test, the fork's QuickCheck suites (`parsec-traced-trace`, `parsec-traced-diff`) and the Rust property tests read both variables. A failure prints how to replay it: the differential test prints the seed it used (drawn at random when `P101_QC_SEED` is unset) as `Replay with: P101_QC_SEED=...`, and the Rust tests print the seed.

The case count is exactly how many cases a Haskell property runs: the differential test and the fork's suites compare QuickCheck's own count with it and fail if they differ. Coverage (`cover`, for example that enough generated inputs parse) is checked in a separate QuickCheck run with `checkCoverage`, because `checkCoverage` doesn't stop at the case count: it runs until it is statistically sure the coverage holds or doesn't. That run starts at 100 cases and takes as many more as it needs, whatever `P101_QC_SCALE` is. In the differential test it checks only the generator (GHC parses the generated inputs), so it doesn't use the browser build; in the fork's suites it runs the whole property again.

Pull requests run 40 differential cases per grammar; the weekly run 300 times `P101_QC_SCALE`, so 1500. The plain `json` and `expr` generators and the `ints` grammar are left out on purpose: they show the known MicroHs differences (Double rounding, 32-bit `Int`), issue #17. Add them back when that is fixed.

## The guard's lexer port

`runtime/worker/guard.js` checks a user module before MicroHs compiles it, and to know where a comment, string or operator ends it lexes the module with a hand port of MicroHs's lexer. A port that drifted from MicroHs could let a refused import or name through. `runtime/worker/guard-lexer.sha256` holds the sha256 of each MicroHs file the port follows (`src/MicroHs/Lex.hs`, `Compile.hs` for `hasLangCPP`, `Ident.hs`, `lib/Data/Char.hs` and its Unicode tables) at `MICROHS_COMMIT`, and `ci/check-guard-lexer.sh` in the MicroHs job fails when one differs. A pin bump that leaves them alone passes. One that changes them fails until someone has diffed each changed file between the two pins, ported the change to `guard.js` with a test, and updated the hash; the comment at the top of the hash file lists what each file covers. The check uses `$DEPS/MicroHs` when the job built MicroHs from the pins, and otherwise fetches just those files at the pinned commit.

## The editor's suggestion tables

The grammar editor suggests names as you type (`ui/js/complete.js`): what the grammar defines, and what the modules it imports export, each with its type and the first sentence of its doc. The second half comes from `ui/js/complete-data.js`, which `ui/scripts/complete-data.mjs` writes from `parsec-traced/src` and MicroHs's `lib/` at `MICROHS_COMMIT`, for the modules on `ALLOWED` in `runtime/worker/guard.js`. `ci/check-complete-data.sh` in the App job fails when the committed file is not what the script makes now: a change to the fork's exports or docs, to `ALLOWED`, or a pin bump, then needs `node ui/scripts/complete-data.mjs --microhs path/to/MicroHs` and the new file committed. Like the lexer check it uses `$DEPS/MicroHs` when there is one, and otherwise fetches just `lib/` at the pinned commit. `ui/js/complete-data.test.mjs`, in the Lint job, checks the Parsec half and the pin without MicroHs.

## Kani proofs

`crates/trace-contract/src/proofs.rs` proves, with [Kani](https://model-checking.github.io/kani/), that `SpanIndex` is right for every list of up to four spans with any nesting: building and walking the index doesn't panic or index out of bounds, every loop ends, and parent, subtree end, children, roots and lineage are the tree as the trace contract defines it. One harness per length (`no_spans` to `four_spans`); a single harness over a length the solver doesn't know ran out of memory. For every length there is a written proof by induction in the doc of `SpanIndex::new`, and `src/invariant.rs` checks its invariant after every span of 3,000 short lists and seven long ones (a machine-checked proof for every length is planned, with Creusot). That the index needs no deeper stack for a deeper trace isn't a proof here: it has no recursion, and `tests/spans.rs` runs 100,000 nested spans on a 64 KiB stack.

CI doesn't run them (Kani isn't installed there, and they take about 10 minutes). Run them after changing `SpanIndex`, one harness at a time on a machine with little memory:

```sh
cargo install --locked kani-verifier && cargo kani setup   # once
for h in no_spans one_span two_spans three_spans four_spans; do
  (ulimit -v 3500000; cargo kani -p trace-contract --harness "$h") || break
done
```

On a 4-core 2.3 GHz laptop, Kani 0.68: `three_spans` about 3 minutes, `four_spans` about 6, each under 3.5 GB.

## Caches, reuse and cost

While the repository is private, runs use the account's Actions minutes. The build caches and the records of passing results are written only by `main`; pull requests read them. The one exception is `actions/setup-node`'s npm cache, which a pull request also saves; GitHub scopes it to that pull request, so no other branch can read it.

The caches first fill when the first push to `main` runs the MicroHs, Haskell and Rust jobs, that is, when the Phase 0 code merges. Until then a push to `main` only runs Lint and saves nothing.

- **Reuse of passing results.** For the Rust, Haskell, MicroHs and App jobs, `detect` hashes everything the job reads (its part's files, `ci/` and the workflow; for Rust every `*.rs` and `Cargo.toml` anywhere plus the Cargo, toolchain and lint config, and the `spike/` files the tests `include_str!`; for Haskell and MicroHs also `parsec-traced/`; for App `ui/`, the crates, `runtime/worker/`, `spike/`, `parsec-traced/` and `.github/actions/`). A job that starts reading a new file must add it to its hash in the `keys` step. After a job passes on `main`, that hash is recorded. A pull request whose inputs for that job are byte-for-byte the same doesn't run the job again; the run's summary says which jobs were reused. Pushes to `main` and the weekly run always run everything.
- The MicroHs job caches native `mhs` with its packages and the finished web build (about 15 MB), keyed on the pins, the build scripts and `parsec-traced/`. On a miss it rebuilds both from the pins (about 3 minutes).
- **How the App job gets the MicroHs build.** The MicroHs and App jobs both use the composite action `.github/actions/microhs-web`, which holds the cache keys: it restores the web build from the cache `main` wrote, or builds it from the pins on a miss. An artifact from the MicroHs job would not do: that job is skipped on a pull request whose inputs equal a passing run on `main`, and the App job would wait the MicroHs job's 12 minutes when it does run. Building the app inside the MicroHs job would rerun its Haskell and browser tests on every `ui/` change. The cost: a pull request that changes the web build's inputs builds MicroHs twice, about 3 to 4 minutes more.
- Chrome for Testing is cached as the downloaded zip, which is checked against its sha256 every run before it is unzipped (`.github/actions/chrome-for-testing`, used by the MicroHs and App jobs and the deploy workflow).
- Rust builds are cached with `Swatinem/rust-cache`.

Every Sunday, and on request, the workflow builds MicroHs fresh with no caches and runs the deep QuickCheck counts. A weekly run for a commit whose deep run already passed is skipped, so a quiet week costs almost nothing.

On GitHub's runners in December 2026, in billed minutes (each job is rounded up to a whole minute):

| Run | Billed minutes |
| --- | --- |
| Pull request that only touches docs, before the Phase 0 code lands | about 3 (measured) |
| Pull request that only touches docs, after it lands (Rust, Haskell and MicroHs reused) | about 3 to 4 (estimate) |
| Pull request that changes the spike, no caches yet | about 17 (measured: 18 with the debug test run, since dropped) |
| Pull request that changes the spike, warm caches | about 12 (estimate) |
| Push to `main` after a merge | same as the pull request |
| Weekly deep run, when `main` moved | about 55 (estimate) |

To stop the weekly run, delete the `schedule:` lines in the workflow.

## Supply chain

Every action is pinned to a full commit hash. The CI's own tools (actionlint, lychee, cargo-deny, trunk, wasm-bindgen) are downloaded at pinned versions and checked against their sha256 in `ci/install-tools.sh`; the JavaScript tools are pinned in `ci/js/package-lock.json`, and Playwright in `spike/bench/package-lock.json`, `runtime/e2e/package-lock.json` and `ui/e2e/package-lock.json`. The workflow's token can only read the repository.

## Known gaps

- `spike/hs/P101Driver.hs` uses MicroHs internals, so GHC skips it (`ci/ghc-skip.txt`), and CI only builds the `parsec` web variant, so nothing compiles it.
- `ui/index.html` doesn't ask for `wasm-opt` (no `data-wasm-opt`), so the app's wasm is not run through it. Turning it on would make trunk download `wasm-opt` unless one is on `PATH`; pin it in `Trunk.toml` (`[tools] wasm_opt`) and in `ci/install-tools.sh` first.
- CI doesn't run the Kani proofs (see "Kani proofs").
- The smoke test runs only in Chrome. The worker's own browser tests (MicroHs job) also cover Firefox.
- A pull request runs its own copy of the workflow, so a pull request can loosen its own gate. Read every change under `.github/`, `ci/` and `deny.toml` as closely as code.

## Running the checks locally

```sh
ci/install-tools.sh actionlint lychee cargo-deny   # into ~/.local/bin
npm ci --prefix ci/js
ci/detect.sh && ci/check-repo.sh
actionlint
shellcheck $(git ls-files '*.sh')
npx --prefix ci/js eslint --max-warnings 0 -c ci/js/eslint.config.mjs $(git ls-files '*.js' '*.cjs' '*.mjs')
npx --prefix ci/js tsc -p ci/js/tsconfig.json
npx --prefix ci/js markdownlint-cli2 --config ci/js/.markdownlint-cli2.jsonc
ci/check-workspace.sh
ci/check-guard-lexer.sh   # or ci/check-guard-lexer.sh path/to/MicroHs, a clone with the pinned commit
ci/check-complete-data.sh   # or ci/check-complete-data.sh path/to/MicroHs, as above
cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo deny --all-features --locked check
ci/haskell-check.sh   # needs ghc with QuickCheck, tasty and tasty-hunit, and hlint
```

The MicroHs job's steps are the commands in `spike/README.md`, plus `node ci/check-browser.cjs` on the benchmark output.

The App job's steps, with the MicroHs web build in `~/p101-throwaway/build/parsec` (see `ui/README.md`):

```sh
ui/scripts/dev.sh build --release --dist ~/p101-throwaway/dist
rm -f ~/p101-throwaway/dist/.trunk-lock
(source ci/budgets.env && ci/check-static-bundle.sh ~/p101-throwaway/dist "$APP_BUNDLE_BROTLI_MAX")
npm ci --prefix ui/e2e
node ui/e2e/smoke.cjs ~/p101-throwaway/dist /path/to/chrome --shots ~/p101-throwaway/shots
```

`smoke.cjs` takes `--only worker` or `--only fixtures` to run half of it, and `--base /sub/path/` for a site built with `--public-url`. The whole test takes about a minute and a half on a 0.9 GHz laptop; its timeouts (4 minutes to boot, 2 a run) leave room for slower ones.

## Deploy

`.github/workflows/deploy.yml` runs only by hand (Actions, Deploy, Run workflow). Its build job builds the release site for `/`, or for `/<repository name>/` when `P101_PAGES` is `true`, or for the `public-url` input. It checks the site as the App job does, plus its `_headers`, runs the smoke test against it at that path, and keeps it as the workflow artifact `parsec101-site` for 30 days. Download it and serve it from any static host at that path.

The repository variable `P101_HOST` (`cloudflare` or `cranl`) turns on a job that deploys the site to that host at `/` and checks the live site; [deploy.md](deploy.md) has the owner's steps. The Pages job deploys the site to GitHub Pages, and runs only on `main` and only if the repository variable `P101_PAGES` is `true`; a run on another branch builds the artifact and stops there. Without the variable the job is skipped and the run still passes. The site is on Cloudflare, so the variable is unset. To use Pages instead, which needs a public repository or a plan with private Pages, the owner unsets `P101_HOST`, sets Pages' source to GitHub Actions, and sets `P101_PAGES` to `true` (Settings, Secrets and variables, Actions, Variables). Only that job can write to Pages (`pages: write`, `id-token: write`); the build job's token only reads the repository.
