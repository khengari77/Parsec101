#!/usr/bin/env bash
# Issue #2: compile each grammar + Harness natively with mhs and with GHC,
# run both on the short examples and compare the JSON output.
# Usage: scripts/smoke-native.sh [WORKDIR]
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
work="${1:-/tmp/parsec101-smoke}"
export PATH="$HOME/.mcabal/bin:$PATH"
status=0
for g in date json expr; do
  d="$work/$g"; mkdir -p "$d/ex"
  cp "$here/hs/Harness.hs" "$here/grammars/$g/UserParser.hs" "$d/"
  python3 -I -c 'import json,sys,os
ex=json.load(open(sys.argv[1])); d=sys.argv[2]
for i,s in enumerate(ex): open(os.path.join(d,str(i)),"w").write(s)
open(os.path.join(d,"n"),"w").write(str(len(ex)))' "$here/grammars/$g/examples.json" "$d/ex"
  ( cd "$d"
    t0=$(date +%s.%N); mhs -i. Harness -omhs-harness >/dev/null; t1=$(date +%s.%N)
    ./mhs-harness > mhs.out
    ghc -O0 -v0 -package parsec -main-is Harness Harness.hs -outputdir ghc-out -o ghc-harness
    ./ghc-harness > ghc.out
    printf '%-5s mhs compile %.2fs  ' "$g" "$(echo "$t1 - $t0" | bc)"
    if cmp -s mhs.out ghc.out; then echo "same output as GHC"; else echo "DIFFERS from GHC"; diff mhs.out ghc.out || true; status=1; fi )
done
exit $status
