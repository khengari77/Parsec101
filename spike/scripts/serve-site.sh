#!/usr/bin/env bash
# Lays out the benchmark site (spike/ plus the web build and generated inputs)
# and serves it. Usage: scripts/serve-site.sh BUILD_DIR SITE_DIR [PORT]
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
build="${1:?build dir}"; site="${2:?site dir}"; port="${3:-8101}"
mkdir -p "$site"
for d in web bench hs grammars; do ln -sfn "$here/$d" "$site/$d"; done
ln -sfn "$build" "$site/build"
python3 -I "$here/bench/gen_inputs.py" "$site/inputs"
cd "$site" && exec python3 -m http.server "$port" --bind 127.0.0.1
