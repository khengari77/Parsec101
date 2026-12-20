# parsec-traced

This is parsec 3.1.18.0, imported unchanged from Hackage
(`parsec-3.1.18.0.tar.gz`, sha256
`402f9f133a71462678f9c257934f504f55e441d70c54a73ee70582182450d0af`), plus
Parsec101's changes. The first commit that touches this directory is the
unchanged import, so `git diff <that commit> -- parsec-traced/` shows exactly
what we changed.

The changes add a trace of a parse: offsets, a log of named spans, and a log
of attempts. They are described in `docs/build-plan.md`, under "Changes inside
the fork". Phase 1, issue #8.

Rules:

- The package keeps the name `parsec` and its module names, so users' parsers
  import `Text.Parsec` as usual.
- Keep the patch small and confined to a few modules (`Text.Parsec.Prim`
  mostly). Nothing exported changes type or behaviour: a parser gives the same
  result and the same error with or without the trace.
- It builds under GHC and MicroHs. Upstream's test suites run under GHC in
  CI's Haskell job (`ci/haskell-check.sh`); MicroHs builds it in
  `spike/scripts/setup-native.sh`.
- The licence stays parsec's BSD-2-Clause (`LICENSE`).

To build and test it locally with cabal, from the repository root:

```sh
cabal test all
```
