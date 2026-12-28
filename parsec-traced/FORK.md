# parsec-traced

This is parsec 3.1.18.0, imported unchanged from Hackage
(`parsec-3.1.18.0.tar.gz`, sha256
`402f9f133a71462678f9c257934f504f55e441d70c54a73ee70582182450d0af`), plus
Parsec101's changes. The git tag `parsec-upstream-3.1.18.0` marks the
unchanged import, so `git diff parsec-upstream-3.1.18.0 -- parsec-traced/`
shows exactly what we changed.

Our changes so far:

- The package is named `parsec-traced`, so a test can depend on it and on
  Hackage's `parsec` at the same time. The module names are unchanged, so
  users' parsers still import `Text.Parsec`.
- `test-traced/Quadratic.hs` (the `parsec-traced-quadratic` test suite)
  replaces `parsec-issue171` in CI. Upstream's test asserts that a parse takes
  under 200 ms of CPU, which slower machines miss; ours checks that the time
  grows linearly with the input instead. `test/issue171.hs` is unchanged.

- The trace (Phase 1, issue #8). `Text.Parsec.Trace.runParserTraced` runs a
  parser and returns, besides its result, a code-point offset, the spans of
  the labels on the path to the result, and the attempt log (`EvEnter`,
  `EvOk`, `EvFailEmpty`, `EvFailConsumed`, `EvRewind`, `EvCommit`). The
  offset is a hidden field of `SourcePos`; the trace travels as an extra
  argument of the internal continuations in `Text.Parsec.Prim`, so no
  exported type changes. Options: token events (off by default) and a cap on
  events and spans (2000 by default; past it the result is marked
  truncated, and 0 turns tracing off). The modules that hold the trace's
  internals (`Text.Parsec.Pos.Internal`, `Text.Parsec.Prim.Internal`,
  `Text.Parsec.Trace.Internal`) are hidden: they are not part of the API.
- Known limits of the trace: a parser built with `mkPT` or run with
  `runParsecT` records nothing; `setInput` does not change the offset; a
  position stored with `setParserState` or `updateParserState` brings its
  own offset (0 if made with `newPos`); `catchError` (on a `ParsecT` over a
  monad with `MonadError`) keeps the events from before the parser it
  protects, and drops that parser's own.
- Cost when not tracing: compiled with `-O1`, on 2M characters, `many
  letter` and `sepBy` take about 15% more time than upstream, and a parser
  made of `try` and `<|>` up to about 45% more, with about 25% more
  allocation. The cost is the larger `SourcePos` and one more value captured
  by each continuation, spread thinly. Space is constant, as upstream's.
  The traced cost in the browser build is not written up yet; local numbers are
  in `docs/roadmap.md`, "Order of work".
- `Text.Parsec.Trace.Run` (a new module) is the playground's harness:
  `runExamples parser` reads the examples from `ex/`, traces each, and
  prints the trace JSON, version 1 (`docs/build-plan.md`), between markers.
  `renderRun` is the pure part. The Rust types in `crates/trace-contract`
  define the document.
- `golden/`: the trace JSON that GHC prints for the spike grammars and for
  `golden/grammars/*`. Those cover every event kind, non-ASCII input and
  labels, the cap, and examples that throw. `ci/golden.sh` rewrites the files, and CI runs
  `ci/golden.sh --check`. The contract crate decodes them and checks
  their rules. The browser build must print the same text for the
  golden-only grammars.

Tests of our own, in `test-traced/`:

- `parsec-traced-trace`: unit cases for each event kind and for code-point
  offsets (emoji, Arabic), and QuickCheck properties of the trace on random
  parsers: the offset is the code points consumed; spans nest, in input
  order, inside the consumed input; label events bracket, and none ends
  before it starts; the cap is kept; and the label events, spans and result
  are what a reference model of the combinators predicts. The model leaves
  out token events and where a failure ends (the error's offset, which
  depends on how parsec merges errors).
- `parsec-traced-diff`: the fork against upstream parsec 3.1.18.0, on random
  parsers (with user state and `getPosition`, and again over `ReaderT` and
  `Either` under `local` and `catchError`) and on an expression grammar
  built with `Text.Parsec.Token` and `Text.Parsec.Expr`, traced and
  untraced: the same result, end position and user state, or the same error
  (its position, each message, and its rendering). It needs the cabal flag
  `upstream-diff`, which `cabal.project` sets; CI builds upstream from the
  tag.
- `parsec-traced-space`: constant space. `<|>`, `try` and a label, inside a
  loop and around a whole parse, untraced and traced, over 2M characters:
  the peak live heap must stay under 8 MB (upstream's is about 30 KB).

The QuickCheck suites read `P101_QC_SCALE` (multiplies the number of cases)
and `P101_QC_SEED` (fixed seed; random when unset, and a failure prints the
seed to replay). Each property runs exactly its count of cases (500 in
`parsec-traced-trace`, 1000 in `parsec-traced-diff`) times `P101_QC_SCALE`,
and the test fails if QuickCheck ran a different number. Its coverage (the
`cover` lines, such as how many cases parse) is then checked in a second
run with `checkCoverage`, which ignores the count and runs until QuickCheck
is statistically sure: from 100 cases, as many more as it needs, whatever
`P101_QC_SCALE` is.

Rules:

- Keep the module names, and keep the patch small and confined to a few
  modules (`Text.Parsec.Prim` mostly). Nothing exported changes type or
  behaviour: a parser gives the same result and the same error with or
  without the trace.
- It builds under GHC and MicroHs. Its test suites run under GHC in CI's
  Haskell job (`ci/haskell-check.sh`), and `-Wall` warnings in `src/` or
  `test-traced/` fail that job. MicroHs installs it with
  `spike/scripts/install-fork.sh`.
- The licence stays parsec's BSD-2-Clause (`LICENSE`).

To build and test it locally with cabal:

```sh
cd parsec-traced
cabal test parsec-tests parsec-issue127 parsec-issue175 \
  parsec-traced-quadratic parsec-traced-space parsec-traced-trace \
  parsec-traced-diff
```

`parsec-issue171` is left out because of its machine-dependent 200 ms bound.
