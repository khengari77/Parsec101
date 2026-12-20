#!/usr/bin/env bash
# Issue #2: compile each grammar + Harness natively with mhs and with GHC,
# run both on the short examples and compare the trace JSON byte for byte.
# The golden-only grammars (parsec-traced/golden/grammars: commit and
# rewind, non-ASCII input and labels, the cap) run too, with their `cap`
# and `tokens` files.
# Usage: scripts/smoke-native.sh [WORKDIR]
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
# GHC compiles the same parsec MicroHs uses, the repository's parsec-traced,
# from source. PARSEC_SRC can point at another parsec source tree.
PARSEC_SRC="$(cd "${PARSEC_SRC:-$here/../parsec-traced/src}" && pwd)"
ghc_parsec=(-XHaskell2010 -hide-package parsec -i"$PARSEC_SRC")
work="${1:-/tmp/parsec101-smoke}"; mkdir -p "$work"; work="$(cd "$work" && pwd)"
export PATH="$HOME/.mcabal/bin:$PATH"
status=0
for gdir in "$here"/grammars/date "$here"/grammars/json "$here"/grammars/expr "$here"/../parsec-traced/golden/grammars/*; do
  g=$(basename "$gdir")
  d="$work/$g"; mkdir -p "$d/ex"
  cp "$here/hs/Harness.hs" "$gdir/UserParser.hs" "$d/"
  python3 -I -c 'import json,sys,os
ex=json.load(open(sys.argv[1], encoding="utf-8")); d=sys.argv[2]
for i,s in enumerate(ex): open(os.path.join(d,str(i)),"w",encoding="utf-8",newline="").write(s)
open(os.path.join(d,"n"),"w").write(str(len(ex)))' "$gdir/examples.json" "$d/ex"
  if [ -f "$gdir/cap" ]; then cp "$gdir/cap" "$d/ex/cap"; fi
  if [ -f "$gdir/tokens" ]; then echo 1 > "$d/ex/tokens"; fi
  # No subshell here: a status=1 set inside one would be lost (shellcheck SC2031).
  cd "$d"
    t0=$(date +%s.%N); mhs -i. Harness -omhs-harness >/dev/null; t1=$(date +%s.%N)
    ./mhs-harness > mhs.out
    ghc -O0 -v0 "${ghc_parsec[@]}" -main-is Harness Harness.hs -outputdir ghc-out -o ghc-harness
    ./ghc-harness > ghc.out
    printf '%-5s mhs compile %.2fs  ' "$g" "$(echo "$t1 - $t0" | bc)"
    if cmp -s mhs.out ghc.out; then echo "same output as GHC"; else echo "DIFFERS from GHC"; diff mhs.out ghc.out || true; status=1; fi
done
exit $status
