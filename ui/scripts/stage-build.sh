#!/usr/bin/env bash
# Trunk's post_build hook (Trunk.toml): copies into the site being built
# ($TRUNK_STAGING_DIR) everything that isn't Rust or CodeMirror:
#   worker/<hash>/  runtime/worker/*.js, the Web Worker
#   build/<hash>/   mhs-embed.js and mhs-embed.wasm from $P101_BUILD_DIR (the
#                   MicroHs web build, made by spike/scripts/build-web.sh)
#   build/Harness.<hash>.hs.txt  spike/hs/Harness.hs
#   build/parse-check.<hash>.wasm  crates/parse-check as its own wasm module,
#               which the page loads after the worker's first answer for the
#               edit pause (ui/src/parsecheck.rs): $P101_PARSE_CHECK_WASM, or
#               else built by crates/parse-check/build-wasm.sh (needs clang
#               with the wasm32 target)
#   fixtures/   for ?fixture=<name>: golden/<name>.json from parsec-traced/golden,
#               and grammars/<name>/ from spike/grammars and
#               parsec-traced/golden/grammars, with UserParser.hs renamed to
#               UserParser.hs.txt, and cap and tokens (the options the golden
#               file was made with) in options.json, {"cap": N|null, "tokens": bool}
#   THIRD_PARTY_NOTICES.txt  every third-party component and its licence
#               texts (scripts/third-party-notices.cjs); needs ui/js/node_modules
#               (npm ci --prefix ui/js) for the npm packages' texts
# <hash> is a hash of the content, and index.html gets the four URLs as
# <meta name="p101-worker">, "p101-build", "p101-harness" and
# "p101-parse-check", which the app reads. So each deploy that changes them
# has new URLs, and a browser never pairs a page with a worker, MicroHs build,
# harness or parse check cached from another deploy. The worker still loads its sibling scripts and mhs-embed.wasm by
# plain names, from its own folder and the build folder.
# Then hash-assets.cjs moves wasm-bindgen's snippets (CodeMirror) out of
# snippets/, whose path is the crate's and not the content's, and names every
# JS, wasm, CSS and SVG file at the top <stem>-<sha256/16><ext>, with
# index.html's links and integrity updated to match. Last, site-headers.cjs
# writes _headers: hashed URLs immutable, everything else no-cache, for hosts
# that read it (Cloudflare); ci/check-asset-urls.cjs checks each path's rules.
# ci/check-asset-urls.cjs checks this on a staged site.
# Files are copied, never linked, and every name ends in an extension a
# static host serves: ci/check-static-bundle.sh refuses symlinks and other
# file types (.hs, no extension).
# Without $P101_BUILD_DIR the site still builds and ?fixture= works; only
# real runs fail (the worker can't load the build). Without a clang for
# parse-check it builds without the parse check, so code edits always wait
# 700 ms, and ci/check-asset-urls.cjs refuses it. Without ui/js/node_modules
# it builds with no notices, which ci/check-static-bundle.sh refuses.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
ui="$(cd "$here/.." && pwd)"
root="$(cd "$ui/.." && pwd)"
site="${TRUNK_STAGING_DIR:?run by trunk (TRUNK_STAGING_DIR is unset)}"
build="${P101_BUILD_DIR:-$HOME/p101-throwaway/build/parsec}"

# The first 16 hex digits of a sha256 over the names and contents of the files
# in folder $1 (of `sha256sum *` there), or of file $1. ci/check-asset-urls.cjs
# computes the same.
hash_dir() { (cd "$1" && export LC_ALL=C && sha256sum -- * | sha256sum | cut -c1-16); }
hash_file() { sha256sum < "$1" | cut -c1-16; }

mkdir -p "$site/worker/new" "$site/build/new" "$site/fixtures"
cp "$root"/runtime/worker/*.js "$site/worker/new/"
worker_hash="$(hash_dir "$site/worker/new")"
mv "$site/worker/new" "$site/worker/$worker_hash"
if [ -f "$build/mhs-embed.js" ] && [ -f "$build/mhs-embed.wasm" ]; then
  cp "$build/mhs-embed.js" "$build/mhs-embed.wasm" "$site/build/new/"
  build_hash="$(hash_dir "$site/build/new")"
  mv "$site/build/new" "$site/build/$build_hash"
else
  echo "stage-build: no MicroHs build in ${build} (set P101_BUILD_DIR); real runs will fail, ?fixture= works" >&2
  rmdir "$site/build/new"
  build_hash=none
fi
harness="build/Harness.$(hash_file "$root/spike/hs/Harness.hs").hs.txt"
cp "$root/spike/hs/Harness.hs" "$site/$harness"
parse_check="${P101_PARSE_CHECK_WASM:-}"
if [ -z "$parse_check" ] && ! parse_check="$("$root/crates/parse-check/build-wasm.sh" | tail -n 1)"; then
  echo "stage-build: parse-check's wasm didn't build (clang with the wasm32 target? set CC_wasm32_unknown_unknown); code edits will wait 700 ms" >&2
  parse_check=""
fi
grep -q '</head>' "$site/index.html" || { echo "stage-build: $site/index.html has no </head>" >&2; exit 1; }
metas="<meta name=\"p101-worker\" content=\"worker/$worker_hash/worker.js\" />"
metas+="<meta name=\"p101-build\" content=\"build/$build_hash/\" />"
metas+="<meta name=\"p101-harness\" content=\"$harness\" />"
if [ -n "$parse_check" ]; then
  checker="build/parse-check.$(hash_file "$parse_check").wasm"
  cp "$parse_check" "$site/$checker"
  metas+="<meta name=\"p101-parse-check\" content=\"$checker\" />"
fi
sed "s|</head>|$metas</head>|" "$site/index.html" > "$site/index.html.new"
mv "$site/index.html.new" "$site/index.html"
node "$here/hash-assets.cjs" "$site"
mkdir -p "$site/fixtures/golden"
cp "$root"/parsec-traced/golden/*.json "$site/fixtures/golden/"
for g in "$root"/spike/grammars/*/ "$root"/parsec-traced/golden/grammars/*/; do
  out="$site/fixtures/grammars/$(basename "$g")"
  if [ -e "$out" ]; then echo "stage-build: two grammars are called $(basename "$g")" >&2; exit 1; fi
  mkdir -p "$out"
  # Sources and examples only, so an editor's backup file never ships.
  for f in "$g"*.hs "$g"*.json; do
    [ -f "$f" ] || continue
    case "$f" in
      *.json) cp "$f" "$out/" ;;
      *) cp "$f" "$out/$(basename "$f").txt" ;;
    esac
  done
  # The options the golden file was made with, always present, so the loader
  # never asks for a file that isn't there (a 404 is a console error).
  cap=null
  if [ -f "${g}cap" ]; then cap="$(tr -d '[:space:]' < "${g}cap")"; fi
  if [ "$cap" != null ] && ! [[ "$cap" =~ ^[0-9]+$ ]]; then echo "stage-build: ${g}cap is not a number" >&2; exit 1; fi
  tokens=false
  if [ -f "${g}tokens" ]; then tokens=true; fi
  printf '{"cap": %s, "tokens": %s}\n' "$cap" "$tokens" > "$out/options.json"
done
if [ -d "$ui/js/node_modules" ]; then
  node "$here/third-party-notices.cjs" "$site/THIRD_PARTY_NOTICES.txt"
else
  echo "stage-build: no ui/js/node_modules (npm ci --prefix ui/js), so no THIRD_PARTY_NOTICES.txt; ci/check-static-bundle.sh will refuse the site" >&2
fi
node "$here/site-headers.cjs" "$site"
