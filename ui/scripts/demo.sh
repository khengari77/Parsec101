#!/usr/bin/env bash
# Builds the release site and serves it with a plain file server on
# http://127.0.0.1:${PORT:-8102}/ : what a static host would serve, with no
# live reload. Ctrl+C stops it.
# Usage: ui/scripts/demo.sh [TRUNK BUILD ARGS...]
#   ui/scripts/demo.sh                          build and serve at /
#   P101_PUBLIC_URL=/parsec101/ ui/scripts/demo.sh   build for a sub-path, serve it there
# Environment: as dev.sh (P101_BUILD_DIR, P101_TOOLS, CARGO_TARGET_DIR,
# CARGO_BUILD_JOBS), and
#   P101_DEMO_DIR    where the site goes, default ~/p101-throwaway/demo
#   P101_PUBLIC_URL  the sub-path, with slashes at both ends, default /
#   PORT             default 8102
set -euo pipefail
ui="$(cd "$(dirname "$0")/.." && pwd)"
root="${P101_DEMO_DIR:-$HOME/p101-throwaway/demo}"
public_url="${P101_PUBLIC_URL:-/}"
port="${PORT:-8102}"
[[ "$public_url" =~ ^/([A-Za-z0-9._-]+/)*$ ]] || { echo "demo.sh: P101_PUBLIC_URL must look like /path/, got: $public_url" >&2; exit 2; }
command -v python3 > /dev/null || { echo "demo.sh: needs python3 for the file server" >&2; exit 1; }

# The site goes under the sub-path inside $root, so the server's root is
# $root. trunk replaces the site folder's contents on every build.
site="$root${public_url%/}"
mkdir -p "$site"
"$ui/scripts/dev.sh" build --release --public-url "$public_url" --dist "$site" "$@"
# trunk 0.22 leaves its build lock in the dist; it is not part of the site.
rm -f "$site/.trunk-lock"
compgen -G "$site/build/*/mhs-embed.wasm" > /dev/null || echo "demo.sh: no MicroHs build in the site; only ?fixture=NAME pages will work" >&2

echo "demo.sh: serving http://127.0.0.1:$port$public_url (Ctrl+C stops it)"
exec python3 -m http.server --bind 127.0.0.1 --directory "$root" "$port"
