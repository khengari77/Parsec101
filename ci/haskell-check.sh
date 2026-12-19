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
# With PARSEC_SRC set to an unpacked parsec source tree (the version MicroHs
# uses, from spike/toolchain.env), that parsec is built once into a private
# package database and used instead of GHC's bundled one.
# Usage: [PARSEC_SRC=.../parsec-X/src] ci/haskell-check.sh   (needs ghc with QuickCheck, and hlint)
set -euo pipefail
cd "$(dirname "$0")/.."
WARN=(-Wall -Wcompat -Widentities -Wincomplete-record-updates -Wincomplete-uni-patterns
      -Wpartial-fields -Wredundant-constraints -Wunused-packages -Werror)
out="$(mktemp -d)"; trap 'rm -rf "$out"' EXIT
status=0
GHCFLAGS=(-XHaskell2010)
if [ -n "${PARSEC_SRC:-}" ]; then
  src="$(cd "$PARSEC_SRC/.." && pwd)"
  echo "== building $(basename "$src") into a private package database"
  db="$out/package.db"; ghc-pkg init "$db"
  cp -r "$src" "$out/parsec-build"
  (cd "$out/parsec-build" &&
    runghc Setup.hs configure -v0 --package-db="$db" --prefix="$out/parsec-inst" --disable-library-profiling &&
    runghc Setup.hs build -v0 && runghc Setup.hs install -v0)
  bundled="$(ghc-pkg --global field parsec version --simple-output | head -1)"
  # Hide only the bundled version; the private one stays exposed.
  GHCFLAGS+=(-package-db "$db" -hide-package "parsec-$bundled")
fi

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
