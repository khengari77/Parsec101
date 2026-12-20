#!/usr/bin/env bash
# Haskell checks with GHC (no MicroHs needed):
#  1. hlint over every tracked .hs file (any hint fails)
#  2. every module that GHC can compile is type-checked with -Wall and more,
#     as errors. ci/ghc-skip.txt lists (as globs) the files GHC should not
#     compile: MicroHs-only modules and test inputs that are not programs.
#     ci/hlint-skip.txt does the same for hlint.
# Today that is the Phase 0 spike: each grammar with the harness and the
# QuickCheck differential test for each of its generators, and the runaway
# programs. Extend this script when a cabal project lands.
# Modules are checked as Haskell2010 (plus their own LANGUAGE pragmas), not
# GHC's default GHC2021, because the same modules must build under MicroHs.
# First, parsec-traced (our parsec fork, the one MicroHs uses) is built with
# its tests, its upstream test suites run, and it is installed into a private
# package database that the type-checks use instead of GHC's bundled parsec.
# Usage: ci/haskell-check.sh   (needs ghc with QuickCheck, tasty and tasty-hunit, and hlint)
set -euo pipefail
cd "$(dirname "$0")/.."
WARN=(-Wall -Wcompat -Widentities -Wincomplete-record-updates -Wincomplete-uni-patterns
      -Wpartial-fields -Wredundant-constraints -Wunused-packages -Werror)
out="$(mktemp -d)"; trap 'rm -rf "$out"' EXIT
status=0
GHCFLAGS=(-XHaskell2010)
echo "== parsec-traced: build with tests, install into a private package database"
db="$out/package.db"; ghc-pkg init "$db"
# A copy, so the build never writes into the checkout.
cp -r parsec-traced "$out/parsec-build"
(cd "$out/parsec-build" &&
  runghc Setup.hs configure -v0 --enable-tests --package-db="$db" --prefix="$out/parsec-inst" --disable-library-profiling &&
  runghc Setup.hs build -v0 && runghc Setup.hs install -v0)
bundled="$(ghc-pkg --global field parsec version --simple-output | head -1)"
# Hide only the bundled version; the private one stays exposed.
GHCFLAGS+=(-package-db "$db" -hide-package "parsec-$bundled")

echo "== parsec-traced: upstream test suites"
suites="$out/parsec-build/dist/build"
for s in parsec-tests parsec-issue127 parsec-issue175; do
  if "$suites/$s/$s" > "$out/$s.log" 2>&1; then echo "ok   $s"; else cat "$out/$s.log"; echo "FAIL $s"; status=1; fi
done
# parsec-issue171 asserts that a parse takes under 200 ms of CPU. That is a
# machine-speed bound: unchanged upstream code takes about 245 ms on a 4-core
# laptop. The bug it guards against was quadratic and took seconds, so the
# bound here is 2000 ms, read from the time the test prints.
"$suites/parsec-issue171/parsec-issue171" > "$out/issue171.log" 2>&1 || true
ms="$(grep -oE '[0-9]+ milliseconds' "$out/issue171.log" | head -1 | cut -d' ' -f1)"
if [ -n "$ms" ] && [ "$ms" -lt 2000 ]; then echo "ok   parsec-issue171 (${ms} ms, bound 2000)"
else cat "$out/issue171.log"; echo "FAIL parsec-issue171 (${ms:-no time printed} ms, bound 2000)"; status=1; fi

# listed FILE PATTERN-FILE: is FILE matched by a glob line in PATTERN-FILE?
listed() {
  local pat
  [ -f "$2" ] || return 1
  while IFS= read -r pat; do
    case "$pat" in ''|'#'*) continue ;; esac
    # shellcheck disable=SC2053  # the pattern is a glob on purpose
    [[ "$1" == $pat ]] && return 0
  done < "$2"
  return 1
}

mapfile -t hs < <(git ls-files '*.hs')
[ "${#hs[@]}" -gt 0 ] || { echo "no Haskell files"; exit 0; }
lint=()
for f in "${hs[@]}"; do listed "$f" ci/hlint-skip.txt || lint+=("$f"); done

echo "== hlint (${#lint[@]} files)"
[ "${#lint[@]}" -eq 0 ] || hlint --hint=ci/hlint.yaml "${lint[@]}" || status=1

compiled=()
tc() { # NAME GHC-ARGS... : type-check without code generation
  local name="$1"; shift
  if ghc -fno-code -v0 "${GHCFLAGS[@]}" "${WARN[@]}" -outputdir "$out/$name" "$@"; then echo "ok   $name"; else echo "FAIL $name"; status=1; fi
}

if [ -f spike/test/Differential.hs ]; then
  echo "== GHC -Wall -Werror: spike grammars, harness and differential tests"
  for gdir in spike/grammars/*/; do
    g=$(basename "$gdir")
    for gen in spike/test/gen/"$g" spike/test/gen/"$g"-*; do
      [ -f "$gen/Gen.hs" ] || continue
      tc "$(basename "$gen")" -i"$gdir" -ispike/hs -i"$gen" spike/test/Differential.hs
      compiled+=("$gdir"UserParser.hs spike/hs/Harness.hs "$gen/Gen.hs" spike/test/Differential.hs)
    done
  done
fi

# Every other .hs file on its own, unless it is listed as MicroHs-only.
for f in "${hs[@]}"; do
  if printf '%s\n' "${compiled[@]}" | grep -qxF -- "$f"; then continue; fi
  if listed "$f" ci/ghc-skip.txt; then echo "skip $f (ci/ghc-skip.txt)"; continue; fi
  tc "$(echo "$f" | tr '/.' '__')" -i"$(dirname "$f")" "$f"
done
exit "$status"
