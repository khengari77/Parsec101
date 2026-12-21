#!/usr/bin/env bash
# Lays out the runtime's test site: the worker scripts, the MicroHs web build,
# the harness, the Rust worker client (built for wasm32 with its JavaScript
# API and run through wasm-bindgen), the grammars, the runaway programs and
# the test page. SITE_DIR must not exist yet.
# Usage: runtime/e2e/make-site.sh BUILD_DIR SITE_DIR
# Needs cargo with the wasm32-unknown-unknown target, and wasm-bindgen at the
# version ci/install-tools.sh pins.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
build="$(cd "${1:?usage: make-site.sh BUILD_DIR SITE_DIR}" && pwd)"
site="${2:?usage: make-site.sh BUILD_DIR SITE_DIR}"
mkdir "$site"
site="$(cd "$site" && pwd)"
mkdir "$site/worker" "$site/build" "$site/grammars" "$site/runaway"
cp "$root"/runtime/worker/*.js "$here/fake-worker-v2.js" "$site/worker/"
cp "$build/mhs-embed.js" "$build/mhs-embed.wasm" "$site/build/"
cp "$root/spike/hs/Harness.hs" "$site/build/Harness.hs"
cp -r "$root"/spike/grammars/* "$site/grammars/"
cp "$root"/spike/bench/runaway/*.hs "$site/runaway/"
cp "$here/index.html" "$here/page.mjs" "$site/"
(cd "$root" && cargo build -p worker-client --lib --release --locked --target wasm32-unknown-unknown --features js-api)
wasm-bindgen --target web --no-typescript --out-dir "$site/client" \
  "${CARGO_TARGET_DIR:-$root/target}/wasm32-unknown-unknown/release/worker_client.wasm"
echo "$site"
