#!/usr/bin/env bash
# QuickCheck differential tests: the browser build against GHC, per grammar.
# Usage: scripts/quickcheck.sh BUILD_DIR [CASES] [GRAMMARS...]
# The default grammars are the ones that must pass. The plain json and expr
# generators and the ints grammar fail on purpose: they show the known
# MicroHs differences (Double rounding, 32-bit Int), issue #17.
set -euo pipefail
# GHC uses its bundled parsec unless PARSEC_SRC points at a parsec source tree
# (e.g. the unpacked parsec-3.1.18.0/src), to match the version MicroHs uses.
# Without it GHC and MicroHs may run different parsec versions, and a
# difference found then may be parsec's, not MicroHs's: say so loudly.
if [ -n "${PARSEC_SRC:-}" ]; then
  ghc_parsec=(-XCPP -hide-package parsec -i"$PARSEC_SRC")
  parsec_key="$(cd "$PARSEC_SRC" && pwd | cksum | cut -d' ' -f1)"
else
  ghc_parsec=(-package parsec)
  parsec_key=bundled
  echo "WARNING: PARSEC_SRC is unset, so GHC uses its bundled parsec, which may not be the version MicroHs uses." >&2
fi
here="$(cd "$(dirname "$0")/.." && pwd)"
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
