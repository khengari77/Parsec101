#!/usr/bin/env bash
# Builds parse-check for wasm32-unknown-unknown (the Leptos target) with the
# `ffi` feature, so bench/wasm-bench.cjs can time it in Node, and prints its
# size raw, gzip -9 and brotli -q 11.
#
# tree-sitter-haskell 0.24.1's build script doesn't pass the libc headers that
# tree-sitter ships for wasm32-unknown-unknown, so point the C compiler at
# them (from the tree-sitter-language crate). Needs clang with the wasm32
# target, and `rustup target add wasm32-unknown-unknown`.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo fetch -q --locked
meta=$(cargo metadata --locked --format-version 1)
lang_dir=$(python3 -c '
import json, os, sys
m = json.load(sys.stdin)
p = next(p for p in m["packages"] if p["name"] == "tree-sitter-language")
print(os.path.dirname(p["manifest_path"]))' <<<"$meta")
target_dir=$(python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])' <<<"$meta")
export CFLAGS_wasm32_unknown_unknown="-I$lang_dir/wasm/include"
export CC_wasm32_unknown_unknown="${CC_wasm32_unknown_unknown:-clang}"
cargo build -q --release --locked --target wasm32-unknown-unknown -p parse-check --features ffi
wasm=$target_dir/wasm32-unknown-unknown/release/parse_check.wasm
# shellcheck disable=SC2016  # JavaScript in single quotes, not shell
node -e '
const fs = require("fs"), zlib = require("zlib");
const b = fs.readFileSync(process.argv[1]);
const br = zlib.brotliCompressSync(b, { params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11 } });
console.log(`${process.argv[1]}: ${b.length} raw, ${zlib.gzipSync(b, { level: 9 }).length} gzip, ${br.length} brotli`);
' "$wasm"
# Last line: the path, for callers that check its size.
echo "$wasm"
