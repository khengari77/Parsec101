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

Phase 1 (issue #8) will add a trace of a parse: offsets, a log of named
spans, and a log of attempts, as described in `docs/build-plan.md` under
"Changes inside the fork".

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
cabal test parsec-tests parsec-issue127 parsec-issue175 parsec-traced-quadratic
```

`parsec-issue171` is left out because of its machine-dependent 200 ms bound.
