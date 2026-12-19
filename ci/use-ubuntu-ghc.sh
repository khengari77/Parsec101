#!/usr/bin/env bash
# GitHub's Ubuntu runners put a newer GHC from ghcup first on PATH; the CI uses
# Ubuntu's GHC 9.4.7 (the packaged QuickCheck and parsec are built for it, and
# it is the version in spike/toolchain.env). Puts a directory with links to
# Ubuntu's GHC tools first on PATH for the following steps.
set -euo pipefail
dir="${RUNNER_TEMP:-/tmp}/ubuntu-ghc"
mkdir -p "$dir"
for t in ghc ghc-pkg runghc runhaskell; do
  if [ -x "/usr/bin/$t" ]; then ln -sfn "/usr/bin/$t" "$dir/$t"; fi
done
"$dir/ghc" --version
if [ -n "${GITHUB_PATH:-}" ]; then echo "$dir" >> "$GITHUB_PATH"; fi
