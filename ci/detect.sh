#!/usr/bin/env bash
# Says which parts of the repository exist, so CI jobs for parts that are not
# there yet are skipped (a skipped job counts as passed).
# Writes name=true|false lines to $GITHUB_OUTPUT, or to stdout outside CI.
set -euo pipefail
cd "$(dirname "$0")/.."
# The CI's own files under ci/ don't count as a part.
has() { if [ -n "$(git ls-files -- "$@" ':!ci/' | head -1)" ]; then echo true; else echo false; fi; }
{
  echo "rust=$(has Cargo.toml)"
  echo "haskell=$(has '*.hs')"
  echo "microhs=$(has spike/toolchain.env)"
  echo "app=$(has '**/Trunk.toml' Trunk.toml)"
} > "${tmp:=$(mktemp)}"
cat "$tmp"
if [ -n "${GITHUB_OUTPUT:-}" ]; then cat "$tmp" >> "$GITHUB_OUTPUT"; fi
rm -f "$tmp"
