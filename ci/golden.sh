#!/usr/bin/env bash
# The trace's golden files: parsec-traced/golden/<name>.json is what the
# harness (spike/hs/Harness.hs, Text.Parsec.Trace.Run) prints under GHC for
# the grammar <name> and its examples.json, between the markers: one line
# of trace JSON, version 1. The grammars are spike/grammars/* and
# parsec-traced/golden/grammars/*; a file `cap` or `tokens` in a grammar's
# directory sets that option (ex/cap, ex/tokens).
#
# crates/trace-contract decodes every golden file with the Rust types, and
# the MicroHs job's session test checks that the browser build prints the
# golden-only grammars byte for byte (the UTF-8 test of issue #17).
#
# Usage: ci/golden.sh           write the golden files
#        ci/golden.sh --check   fail if any differs from what GHC prints now
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
check=0
[ "${1:-}" = --check ] && check=1
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

status=0
for gdir in spike/grammars/*/ parsec-traced/golden/grammars/*/; do
  g=$(basename "$gdir")
  d="$work/$g"
  mkdir -p "$d/ex"
  cp spike/hs/Harness.hs "$gdir/UserParser.hs" "$d/"
  python3 -c 'import json, os, sys
ex = json.load(open(sys.argv[1], encoding="utf-8"))
for i, e in enumerate(ex):
    open(os.path.join(sys.argv[2], str(i)), "w", encoding="utf-8", newline="").write(e)
open(os.path.join(sys.argv[2], "n"), "w").write(str(len(ex)))' "$gdir/examples.json" "$d/ex"
  [ -f "$gdir/cap" ] && cp "$gdir/cap" "$d/ex/cap"
  [ -f "$gdir/tokens" ] && echo 1 > "$d/ex/tokens"
  ghc -O0 -v0 -Wall -Werror -XHaskell2010 -hide-package parsec -i"$root/parsec-traced/src" -i"$d" \
    -main-is Harness "$d/Harness.hs" -outputdir "$d/o" -o "$d/harness"
  # The JSON alone: the line without its markers, which the harness prints
  # with no nonce here.
  (cd "$d" && ./harness) | sed -e 's/^@@BEGIN@@//' -e 's/@@END@@$//' > "$d/out.json"
  want="parsec-traced/golden/$g.json"
  if [ "$check" = 1 ]; then
    if cmp -s "$d/out.json" "$want"; then echo "ok   golden $g"
    else echo "FAIL golden $g: differs from $want (regenerate with ci/golden.sh)"; diff "$want" "$d/out.json" | head -c 2000 || true; echo; status=1; fi
  else
    cp "$d/out.json" "$want"; echo "wrote $want"
  fi
done
exit "$status"
