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
  events and spans (10000 by default; past it the result is marked
  truncated, and 0 turns tracing off).
- Known limits of the trace: a parser built with `mkPT` or run with
  `runParsecT` records nothing; `setInput` does not change the offset; a
  position stored with `setParserState` or `updateParserState` brings its
  own offset (0 if made with `newPos`).
- Cost when not tracing: on two micro-benchmarks (issue171's `many`/`sepBy`
  over 2 MB, and a `chainl1` expression over 1.4 MB), compiled with `-O`,
  the median of seven runs is 8% and 18% slower than upstream. Traced cost
  is measured in the browser build (`docs/phase1-results.md`).

Tests of our own, in `test-traced/`:

- `parsec-traced-trace`: unit cases for each event kind and for code-point
  offsets (emoji, Arabic), and QuickCheck properties of the trace on random
  parsers: spans nest and lie inside the consumed input, offsets never
  decrease, the cap is kept, and the attempt log is what a reference model
  of the combinators predicts.
- `parsec-traced-diff`: the fork against upstream parsec 3.1.18.0, on random
  parsers and on an expression grammar built with `Text.Parsec.Token` and
  `Text.Parsec.Expr`, traced and untraced: the same result, or the same
  error (`show` compared). It needs the cabal flag `upstream-diff`, which
  `cabal.project` sets; CI builds upstream from the tag.

The QuickCheck suites read `P101_QC_SCALE` (multiplies the number of cases)
and `P101_QC_SEED` (fixed seed; random when unset, and a failure prints the
seed to replay).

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
  parsec-traced-quadratic parsec-traced-trace parsec-traced-diff
```

`parsec-issue171` is left out because of its machine-dependent 200 ms bound.
