#!/usr/bin/env bash
# The trace's golden files: parsec-traced/golden/<name>.json is what the
# harness (spike/hs/Harness.hs, Text.Parsec.Trace.Run) prints under GHC for
# the grammar <name> and its examples.json, between the markers: one line
# of trace JSON, version 1. The grammars are spike/grammars/* and
# parsec-traced/golden/grammars/*; a file `cap` or `tokens` in a grammar's
# directory is copied to ex/ as that setting.
#
# crates/trace-contract decodes every golden file with the Rust types, and
# the MicroHs job's session test checks that the browser build prints the
# same text for the golden-only grammars (the UTF-8 test of issue #17).
#
# Usage: ci/golden.sh           write the golden files
#        ci/golden.sh --check   fail if any differs from what GHC prints now,
#                               or has no grammar
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
check=0
[ "${1:-}" = --check ] && check=1
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

status=0
declare -A seen
for gdir in spike/grammars/*/ parsec-traced/golden/grammars/*/; do
  g=$(basename "$gdir")
  if [ -n "${seen[$g]:-}" ]; then echo "FAIL golden $g: two grammars have this name (${seen[$g]} and $gdir)"; status=1; continue; fi
  seen[$g]=$gdir
  d="$work/$g"
  mkdir -p "$d/ex"
  cp spike/hs/Harness.hs "$gdir/UserParser.hs" "$d/"
  python3 -I -c 'import json, os, sys
ex = json.load(open(sys.argv[1], encoding="utf-8"))
for i, e in enumerate(ex):
    open(os.path.join(sys.argv[2], str(i)), "w", encoding="utf-8", newline="").write(e)
open(os.path.join(sys.argv[2], "n"), "w").write(str(len(ex)))' "$gdir/examples.json" "$d/ex"
  for f in cap tokens; do
    if [ -f "$gdir/$f" ]; then cp "$gdir/$f" "$d/ex/$f"; fi
  done
  # One output directory for all: the fork is compiled once, and only the
  # grammar and the harness again for each.
  ghc -O0 -v0 -Wall -Werror -XHaskell2010 -hide-package parsec -i"$root/parsec-traced/src" -i"$d" \
    -main-is Harness "$d/Harness.hs" -outputdir "$work/o" -o "$d/harness"
  # The JSON alone: the line without its markers (no nonce here).
  (cd "$d" && ./harness) | sed -e 's/^@@BEGIN@@//' -e 's/@@END@@$//' > "$d/out.json"
  want="parsec-traced/golden/$g.json"
  if [ "$check" = 1 ]; then
    if cmp -s "$d/out.json" "$want"; then echo "ok   golden $g"
    else
      echo "FAIL golden $g: differs from $want (regenerate with ci/golden.sh)"
      python3 -I -c 'import sys
a = open(sys.argv[1], "rb").read(); b = open(sys.argv[2], "rb").read()
i = next((k for k in range(min(len(a), len(b))) if a[k] != b[k]), min(len(a), len(b)))
print("  first difference at byte %d of %d (now) and %d (golden)" % (i, len(a), len(b)))
print("  now:    ", a[max(0, i - 60):i + 100]); print("  golden: ", b[max(0, i - 60):i + 100])' "$d/out.json" "$want" || true
      status=1
    fi
  else
    cp "$d/out.json" "$want"; echo "wrote $want"
  fi
done

# A golden file with no grammar would be decoded forever and checked
# against nothing.
for f in parsec-traced/golden/*.json; do
  g=$(basename "$f" .json)
  if [ -z "${seen[$g]:-}" ]; then echo "FAIL golden $g: $f has no grammar (delete it)"; status=1; fi
done
exit "$status"
