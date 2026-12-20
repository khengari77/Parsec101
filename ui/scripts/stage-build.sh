#!/usr/bin/env bash
# Trunk's post_build hook (Trunk.toml): copies into the site being built
# ($TRUNK_STAGING_DIR) everything that isn't Rust or CodeMirror:
#   worker/     runtime/worker/*.js, the Web Worker
#   build/      mhs-embed.js and mhs-embed.wasm from $P101_BUILD_DIR (the
#               MicroHs web build, made by spike/scripts/build-web.sh), and
#               spike/hs/Harness.hs
#   fixtures/   parsec-traced/golden (traces, golden-only grammars) and
#               spike/grammars, for ?fixture=<name>
#   style/      ui/style/*.css, when it exists
# Without $P101_BUILD_DIR the site still builds and ?fixture= works; only
# real runs fail (the worker can't load the build).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
ui="$(cd "$here/.." && pwd)"
root="$(cd "$ui/.." && pwd)"
site="${TRUNK_STAGING_DIR:?run by trunk (TRUNK_STAGING_DIR is unset)}"
build="${P101_BUILD_DIR:-$HOME/p101-throwaway/build/parsec}"

mkdir -p "$site/worker" "$site/build" "$site/fixtures"
cp "$root"/runtime/worker/*.js "$site/worker/"
cp "$root/spike/hs/Harness.hs" "$site/build/Harness.hs"
if [ -f "$build/mhs-embed.js" ] && [ -f "$build/mhs-embed.wasm" ]; then
  cp "$build/mhs-embed.js" "$build/mhs-embed.wasm" "$site/build/"
else
  echo "stage-build: no MicroHs build in ${build} (set P101_BUILD_DIR); real runs will fail, ?fixture= works" >&2
fi
cp -r "$root/parsec-traced/golden" "$site/fixtures/golden"
cp -r "$root/spike/grammars" "$site/fixtures/grammars"
if [ -d "$ui/style" ]; then
  mkdir -p "$site/style"
  cp -r "$ui/style/." "$site/style/"
fi
