#!/usr/bin/env bash
# QuickCheck differential tests: the browser build against GHC, per grammar.
# Usage: scripts/quickcheck.sh BUILD_DIR [CASES] [GRAMMARS...]
# The default grammars are the ones that must pass. The plain json and expr
# generators and the ints grammar fail on purpose: they show the known
# MicroHs differences (Double rounding, 32-bit Int), issue #17.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
# GHC compiles the same parsec MicroHs uses, the repository's parsec-traced,
# from source, so a difference found is MicroHs's, not parsec's.
# PARSEC_SRC can point at another parsec source tree.
PARSEC_SRC="$(cd "${PARSEC_SRC:-$here/../parsec-traced/src}" && pwd)"
ghc_parsec=(-XHaskell2010 -hide-package parsec -i"$PARSEC_SRC")
parsec_key="$(echo "$PARSEC_SRC" | cksum | cut -d' ' -f1)"
build="$(cd "${1:?build dir, e.g. build/parsec}" && pwd)"; shift
cases=100
if [ $# -gt 0 ]; then cases="$1"; shift; fi
if [ $# -gt 0 ]; then grammars=("$@"); else grammars=(date json:json-exact expr:expr-exact); fi
export LANG=C.UTF-8
cd "$here"
status=0
# A grammar can be given as GRAMMAR:GENERATORS, e.g. json:json-exact.
for spec in "${grammars[@]}"; do
  g="${spec%%:*}"; gen="${spec#*:}"
  # One build dir per generator set and parsec source, so object files built
  # against one parsec are never reused against another.
  out="/tmp/parsec101-qc/$gen-$parsec_key"; mkdir -p "$out"
  ghc -O0 -v0 "${ghc_parsec[@]}" -package QuickCheck -i"grammars/$g" -ihs -i"test/gen/$gen" \
      -outputdir "$out" -o "$out/differential" test/Differential.hs
  echo "== $g (generators: test/gen/$gen)"
  "$out/differential" "$build" "grammars/$g" "$cases" || status=1
done
exit $status
