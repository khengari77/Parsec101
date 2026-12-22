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
# After hlint, parsec-traced (our parsec fork, the one MicroHs uses) is built
# with its tests (warnings in our code fail), its test suites run, and it is
# installed into a private package database that the type-checks use instead
# of GHC's bundled parsec.
# Usage: ci/haskell-check.sh   (needs ghc with QuickCheck, tasty and tasty-hunit, and hlint)
set -euo pipefail
cd "$(dirname "$0")/.."
WARN=(-Wall -Wcompat -Widentities -Wincomplete-record-updates -Wincomplete-uni-patterns
      -Wpartial-fields -Wredundant-constraints -Wunused-packages -Werror)
out="$(mktemp -d)"; trap 'rm -rf "$out"' EXIT
status=0
GHCFLAGS=(-XHaskell2010)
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

# parsec-traced/ is built and checked as a package above, so it is left out here.
mapfile -t hs < <(git ls-files '*.hs' | grep -v '^parsec-traced/')
[ "${#hs[@]}" -gt 0 ] || { echo "no Haskell files"; exit 0; }
lint=()
for f in "${hs[@]}"; do listed "$f" ci/hlint-skip.txt || lint+=("$f"); done

echo "== hlint (${#lint[@]} files)"
[ "${#lint[@]}" -eq 0 ] || hlint --hint=ci/hlint.yaml "${lint[@]}" || status=1

echo "== parsec-traced: build with tests, install into a private package database"
db="$out/package.db"; ghc-pkg init "$db"
# Upstream parsec 3.1.18.0, for the differential test (parsec-traced-diff):
# the unchanged import, tagged (CI's checkout fetches tags for this).
up=parsec-upstream-3.1.18.0
if ! git rev-parse -q --verify "refs/tags/$up" > /dev/null; then
  echo "FAIL the tag $up is missing: git fetch origin tag $up"; exit 1
fi
mkdir "$out/upstream"
git archive "$up" parsec-traced | tar -x -C "$out/upstream"
if ! (cd "$out/upstream/parsec-traced" &&
      runghc Setup.hs configure -v0 --package-db="$db" --prefix="$out/upstream-inst" --disable-library-profiling &&
      runghc Setup.hs build -v0 && runghc Setup.hs install -v0) > "$out/upstream-build.log" 2>&1; then
  cat "$out/upstream-build.log"; echo "FAIL upstream parsec build"; exit 1
fi
# A copy, so the build never writes into the checkout.
cp -r parsec-traced "$out/parsec-build"
if (cd "$out/parsec-build" &&
    runghc Setup.hs configure -v0 --enable-tests -fupstream-diff --package-db="$db" --prefix="$out/parsec-inst" --disable-library-profiling &&
    runghc Setup.hs build -v1 && runghc Setup.hs install -v0) > "$out/parsec-build.log" 2>&1; then
  # Warnings in our code fail the check. Upstream's own tests (test/) have
  # warnings of their own, and the deprecated-flag warnings come from the
  # .cabal file, so only src/ and test-traced/ count.
  if grep -E '^(src|test-traced)/.*[Ww]arning' "$out/parsec-build.log" > /dev/null; then
    cat "$out/parsec-build.log"; echo "FAIL parsec-traced: warnings in src/ or test-traced/"; status=1
  else echo "ok   parsec-traced build"; fi
  # Hide every package named parsec: GHC's bundled one, and upstream 3.1.18.0
  # in the private database. The fork is the package parsec-traced, with the
  # same module names, so they would clash with it.
  GHCFLAGS+=(-package-db "$db" -hide-package parsec)

  echo "== parsec-traced: test suites"
  # parsec-issue171 is not run: its 200 ms bound depends on the machine.
  # parsec-traced-quadratic checks the same bug without one (parsec-traced/FORK.md).
  suites="$out/parsec-build/dist/build"
  # parsec-traced-trace (the trace) and parsec-traced-diff (against upstream)
  # are QuickCheck properties: P101_QC_SCALE and P101_QC_SEED apply. Each
  # property runs exactly its case count times P101_QC_SCALE, then its
  # coverage is checked in a separate checkCoverage run (parsec-traced/FORK.md).
  for s in parsec-tests parsec-issue127 parsec-issue175 parsec-traced-quadratic parsec-traced-space parsec-traced-trace parsec-traced-diff; do
    if "$suites/$s/$s" > "$out/$s.log" 2>&1; then echo "ok   $s"; else cat "$out/$s.log"; echo "FAIL $s"; status=1; fi
  done
else
  cat "$out/parsec-build.log"; echo "FAIL parsec-traced build"
  exit 1  # the type-checks below need it
fi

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
      tc "$(basename "$gen")" -i"$gdir" -i"$gen" spike/test/Differential.hs
      compiled+=("$gdir"UserParser.hs "$gen/Gen.hs" spike/test/Differential.hs)
    done
    tc "harness-$g" -i"$gdir" spike/hs/Harness.hs
    compiled+=(spike/hs/Harness.hs)
  done
fi

# The golden trace files (parsec-traced/golden): what the harness prints
# now must be what is checked in. It compiles against the fork's source.
echo "== golden trace files"
ci/golden.sh --check || status=1

# Every other .hs file on its own, unless it is listed as MicroHs-only.
declare -A is_compiled
for f in "${compiled[@]}"; do is_compiled[$f]=1; done
for f in "${hs[@]}"; do
  if [ -n "${is_compiled[$f]+x}" ]; then continue; fi
  if listed "$f" ci/ghc-skip.txt; then echo "skip $f (ci/ghc-skip.txt)"; continue; fi
  tc "$(echo "$f" | tr '/.' '__')" -i"$(dirname "$f")" "$f"
done
exit "$status"
