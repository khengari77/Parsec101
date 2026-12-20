#!/usr/bin/env bash
# Installs pinned, checksum-verified release binaries of the CI's own tools
# into DIR (default ~/.local/bin) and puts DIR on GITHUB_PATH when run in CI.
# Usage: ci/install-tools.sh TOOL... [--dir DIR]   TOOL: actionlint | cargo-deny | lychee | trunk | wasm-bindgen
set -euo pipefail

ACTIONLINT_VERSION=1.7.12
ACTIONLINT_SHA256=8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
CARGO_DENY_VERSION=0.22.3
CARGO_DENY_SHA256=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
LYCHEE_VERSION=0.24.2
LYCHEE_SHA256=1f4e0ef7f6554a6ed33dd7ac144fb2e1bbed98598e7af973042fc5cd43951c9a
TRUNK_VERSION=0.22.2
TRUNK_SHA256=26fca8a9952e46cd7d8b8b9a2e2c1786c090fc14b8e10b6678ab4d0f9f1a385f
# Must equal the wasm-bindgen crate version that crates/worker-client pins
# (=0.2.130 in its Cargo.toml); the CLI refuses a wasm file from another version.
WASM_BINDGEN_VERSION=0.2.130
WASM_BINDGEN_SHA256=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f

dir="$HOME/.local/bin"
tools=()
while [ $# -gt 0 ]; do
  case "$1" in
    --dir) dir="$2"; shift 2 ;;
    *) tools+=("$1"); shift ;;
  esac
done
mkdir -p "$dir"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fetch() { # URL SHA256 -> $tmp/archive.tar.gz, verified
  curl -sSfL --retry 3 -o "$tmp/archive.tar.gz" "$1"
  echo "$2  $tmp/archive.tar.gz" | sha256sum -c --quiet
  mkdir -p "$tmp/x" && tar -C "$tmp/x" -xzf "$tmp/archive.tar.gz"
}

for t in "${tools[@]}"; do
  rm -rf "$tmp/x"
  case "$t" in
    actionlint)
      fetch "https://github.com/rhysd/actionlint/releases/download/v$ACTIONLINT_VERSION/actionlint_${ACTIONLINT_VERSION}_linux_amd64.tar.gz" "$ACTIONLINT_SHA256"
      install -m 755 "$tmp/x/actionlint" "$dir/actionlint" ;;
    cargo-deny)
      fetch "https://github.com/EmbarkStudios/cargo-deny/releases/download/$CARGO_DENY_VERSION/cargo-deny-$CARGO_DENY_VERSION-x86_64-unknown-linux-musl.tar.gz" "$CARGO_DENY_SHA256"
      install -m 755 "$tmp/x/cargo-deny-$CARGO_DENY_VERSION-x86_64-unknown-linux-musl/cargo-deny" "$dir/cargo-deny" ;;
    lychee)
      fetch "https://github.com/lycheeverse/lychee/releases/download/lychee-v$LYCHEE_VERSION/lychee-x86_64-unknown-linux-gnu.tar.gz" "$LYCHEE_SHA256"
      install -m 755 "$(find "$tmp/x" -type f -name lychee | head -1)" "$dir/lychee" ;;
    trunk)
      fetch "https://github.com/trunk-rs/trunk/releases/download/v$TRUNK_VERSION/trunk-x86_64-unknown-linux-gnu.tar.gz" "$TRUNK_SHA256"
      install -m 755 "$tmp/x/trunk" "$dir/trunk" ;;
    wasm-bindgen)
      fetch "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$WASM_BINDGEN_VERSION/wasm-bindgen-$WASM_BINDGEN_VERSION-x86_64-unknown-linux-musl.tar.gz" "$WASM_BINDGEN_SHA256"
      install -m 755 "$tmp/x/wasm-bindgen-$WASM_BINDGEN_VERSION-x86_64-unknown-linux-musl/wasm-bindgen" "$dir/wasm-bindgen" ;;
    *) echo "unknown tool: $t" >&2; exit 2 ;;
  esac
  echo "installed $t"
done
if [ -n "${GITHUB_PATH:-}" ]; then echo "$dir" >> "$GITHUB_PATH"; fi
