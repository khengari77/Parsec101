#!/usr/bin/env bash
# Trunk's post_build hook (Trunk.toml): copies into the site being built
# ($TRUNK_STAGING_DIR) everything that isn't Rust or CodeMirror:
#   worker/     runtime/worker/*.js, the Web Worker
#   build/      mhs-embed.js and mhs-embed.wasm from $P101_BUILD_DIR (the
#               MicroHs web build, made by spike/scripts/build-web.sh), and
#               spike/hs/Harness.hs as Harness.hs.txt
#   fixtures/   for ?fixture=<name>: golden/<name>.json from parsec-traced/golden,
#               and grammars/<name>/ from spike/grammars and
#               parsec-traced/golden/grammars, with UserParser.hs renamed to
#               UserParser.hs.txt, and cap and tokens (the options the golden
#               file was made with) in options.json, {"cap": N|null, "tokens": bool}
#   THIRD_PARTY_NOTICES.txt  every third-party component and its licence
#               texts (scripts/third-party-notices.cjs); needs ui/js/node_modules
#               (npm ci --prefix ui/js) for the npm packages' texts
# Files are copied, never linked, and every name ends in an extension a
# static host serves: ci/check-static-bundle.sh refuses symlinks and other
# file types (.hs, no extension).
# Without $P101_BUILD_DIR the site still builds and ?fixture= works; only
# real runs fail (the worker can't load the build). Without ui/js/node_modules
# it builds with no notices, which ci/check-static-bundle.sh refuses.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
ui="$(cd "$here/.." && pwd)"
root="$(cd "$ui/.." && pwd)"
site="${TRUNK_STAGING_DIR:?run by trunk (TRUNK_STAGING_DIR is unset)}"
build="${P101_BUILD_DIR:-$HOME/p101-throwaway/build/parsec}"

mkdir -p "$site/worker" "$site/build" "$site/fixtures"
cp "$root"/runtime/worker/*.js "$site/worker/"
cp "$root/spike/hs/Harness.hs" "$site/build/Harness.hs.txt"
if [ -f "$build/mhs-embed.js" ] && [ -f "$build/mhs-embed.wasm" ]; then
  cp "$build/mhs-embed.js" "$build/mhs-embed.wasm" "$site/build/"
else
  echo "stage-build: no MicroHs build in ${build} (set P101_BUILD_DIR); real runs will fail, ?fixture= works" >&2
fi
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
