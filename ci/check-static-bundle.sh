#!/usr/bin/env bash
# The app ships as one static, client-side bundle with no server part. Checks
# that DIR holds only files a static host serves as they are:
#  - only allowed file types (HTML, JS, wasm, CSS, JSON, images, fonts, text);
#    .br and .gz copies of those are fine
#  - no executables (ELF, #! scripts) and no symlinks
#  - no files that make a static host run code: Cloudflare _worker.js and
#    functions/, Netlify and Vercel function folders, .htaccess, server.*
#  - _headers at the top is allowed: header rules, not code, which the host
#    reads and doesn't serve (ui/scripts/site-headers.cjs writes it)
# and, when MAX_BROTLI is given, that the whole bundle fits that many bytes
# after brotli -q 11. A site (DIR has an index.html) must also have
# THIRD_PARTY_NOTICES.txt listing every third-party component it holds: the
# Rust crates in its wasm (cargo metadata), MicroHs and the parts of
# emscripten in its build, the Hackage packages, parsec and the npm packages
# (ui/scripts/third-party-notices.cjs --check), so cargo and node must be on PATH.
# Usage: ci/check-static-bundle.sh DIR [MAX_BROTLI]
set -euo pipefail
dir="${1:?bundle dir}"; max="${2:-}"
here="$(cd "$(dirname "$0")" && pwd)"
[ -d "$dir" ] || { echo "::error::no bundle at $dir"; exit 1; }
status=0
fail() { echo "::error::$dir/$1: $2"; status=1; }
total=0
while IFS= read -r -d '' path; do
  rel="${path#"$dir"/}"
  if [ -L "$path" ]; then fail "$rel" "symlink in the bundle"; continue; fi
  [ -f "$path" ] || continue
  base="$(basename "$rel")"
  case "/$rel" in
    */_worker.js|*/_routes.json|/functions/*|*/netlify/functions/*|/api/*|*/.htaccess|*/server.*|*/.vercel/*|*/.netlify/*)
      fail "$rel" "makes a static host run server code"; continue ;;
  esac
  if [ "$rel" = _headers ]; then continue; fi
  name="$base"
  case "$name" in *.br|*.gz) name="${name%.*}" ;; esac
  case "${name##*.}" in
    html|htm|js|mjs|wasm|css|json|map|webmanifest|txt|xml|svg|png|jpg|jpeg|gif|webp|avif|ico|woff|woff2|ttf|otf) ;;
    *) fail "$rel" "file type .${name##*.} is not a static web asset" ;;
  esac
  magic=$(head -c4 -- "$path" | od -An -tx1 | tr -d ' \n')
  if [ "$magic" = 7f454c46 ]; then fail "$rel" "ELF executable"; fi
  if cmp -s -n 2 -- "$path" <(printf '#!'); then fail "$rel" "script with a #! line"; fi
  case "$base" in *.br|*.gz) ;; *) total=$((total + $(node "$here/brotli-size.cjs" "$path"))) ;; esac
done < <(find "$dir" -mindepth 1 -print0)
if [ -f "$dir/index.html" ]; then
  node "$here/../ui/scripts/third-party-notices.cjs" --check "$dir/THIRD_PARTY_NOTICES.txt" || status=1
fi
line="static bundle $dir: $(find "$dir" -type f | wc -l) files, $total bytes brotli${max:+ (budget $max)}"
echo "$line"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "- $line" >> "$GITHUB_STEP_SUMMARY"; fi
if [ -n "$max" ] && [ "$total" -gt "$max" ]; then
  echo "::error::bundle $dir is $total bytes brotli, over its budget of $max (ci/budgets.env)"; status=1
fi
exit "$status"
