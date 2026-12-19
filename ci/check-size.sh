#!/usr/bin/env bash
# Fails when FILE is bigger than MAX_BYTES after brotli -q 11. Prints raw/gzip/brotli
# sizes, and adds them to the job summary in CI.
# Usage: ci/check-size.sh FILE MAX_BYTES
set -euo pipefail
f="${1:?file}"; max="${2:?max brotli bytes}"
raw=$(stat -c %s "$f"); gz=$(gzip -9c "$f" | wc -c); br=$(node "$(dirname "$0")/brotli-size.cjs" "$f")
line="$(basename "$f"): raw $raw, gzip $gz, brotli $br (budget $max, $((br * 100 / max))% used)"
echo "$line"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "- $line" >> "$GITHUB_STEP_SUMMARY"; fi
if [ "$br" -gt "$max" ]; then
  echo "::error file=$f::$(basename "$f") is $br bytes brotli, over its budget of $max (ci/budgets.env)"
  exit 1
fi
