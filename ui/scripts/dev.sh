#!/usr/bin/env bash
# Serves the UI with live reload: `trunk serve` on http://127.0.0.1:${PORT:-8101}/.
# Usage: ui/scripts/dev.sh [build|serve] [TRUNK ARGS...]   (default: serve)
#   ui/scripts/dev.sh                       serve, debug build
#   ui/scripts/dev.sh serve --release       serve, release build
#   ui/scripts/dev.sh build --release       build ui/dist/ once
# Environment (defaults suit this machine):
#   P101_BUILD_DIR   the MicroHs web build (mhs-embed.js, mhs-embed.wasm),
#                    default ~/p101-throwaway/build/parsec
#   P101_TOOLS       where trunk and wasm-bindgen are, put first on PATH,
#                    default ~/p101-throwaway/bin
#   CARGO_TARGET_DIR default ~/p101-throwaway/cargo-target-ui
#   CARGO_BUILD_JOBS default 2 (the machine is shared)
#   PORT             default 8101
set -euo pipefail
ui="$(cd "$(dirname "$0")/.." && pwd)"
export P101_BUILD_DIR="${P101_BUILD_DIR:-$HOME/p101-throwaway/build/parsec}"
export PATH="${P101_TOOLS:-$HOME/p101-throwaway/bin}:$HOME/p101-throwaway/bin-l:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/p101-throwaway/cargo-target-ui}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export TMPDIR="${TMPDIR:-$HOME/p101-throwaway/tmp}"
mkdir -p "$TMPDIR"
command -v trunk >/dev/null || { echo "dev.sh: no trunk on PATH; run: ci/install-tools.sh trunk wasm-bindgen --dir ~/p101-throwaway/bin" >&2; exit 1; }
[ -d "$ui/js/node_modules" ] || npm ci --prefix "$ui/js" --no-audit --no-fund
cmd="${1:-serve}"
[ $# -gt 0 ] && shift
cd "$ui"
case "$cmd" in
  serve) exec trunk serve --address 127.0.0.1 --port "${PORT:-8101}" "$@" ;;
  build) exec trunk build "$@" ;;
  *) echo "usage: ui/scripts/dev.sh [build|serve] [TRUNK ARGS...]" >&2; exit 2 ;;
esac
