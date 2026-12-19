#!/usr/bin/env bash
# QuickCheck differential tests: the browser build against GHC, per grammar.
# Usage: scripts/quickcheck.sh BUILD_DIR [CASES] [GRAMMARS...]
set -euo pipefail
# GHC uses its bundled parsec unless PARSEC_SRC points at a parsec source tree
# (e.g. the unpacked parsec-3.1.18.0/src), to match the version MicroHs uses.
if [ -n "${PARSEC_SRC:-}" ]; then ghc_parsec="-XCPP -hide-package parsec -i$PARSEC_SRC"; else ghc_parsec="-package parsec"; fi
here="$(cd "$(dirname "$0")/.." && pwd)"
build="$(cd "${1:?build dir, e.g. build/parsec}" && pwd)"; cases="${2:-100}"; shift 2 || true
grammars=("${@:-date json expr}"); [ $# -eq 0 ] && grammars=(date json expr)
export LANG=C.UTF-8
cd "$here"
status=0
# A grammar can be given as GRAMMAR:GENERATORS, e.g. json:json-exact.
for spec in "${grammars[@]}"; do
  g="${spec%%:*}"; gen="${spec#*:}"
  out="/tmp/parsec101-qc/$gen"; mkdir -p "$out"
  ghc -O0 -v0 $ghc_parsec -package QuickCheck -i"grammars/$g" -ihs -i"test/gen/$gen" \
      -outputdir "$out" -o "$out/differential" test/Differential.hs
  echo "== $g (generators: test/gen/$gen)"
  "$out/differential" "$build" "grammars/$g" "$cases" || status=1
done
exit $status
