#!/usr/bin/env bash
# ui/js/complete-data.js holds the names the grammar editor suggests, made by
# ui/scripts/complete-data.mjs from parsec-traced/src and MicroHs's lib/ at the
# pinned MICROHS_COMMIT. Fails when the committed file is not what they make
# now: a source or the pin moved, and the script has to be run again.
# (ui/js/complete-data.test.mjs checks the Parsec half without MicroHs.)
# Usage: ci/check-complete-data.sh [MICROHS_CLONE]
#   MICROHS_CLONE: a clone with the pinned commit in it, such as $DEPS/MicroHs
#   after a build from the pins. Without one, or when it lacks the commit,
#   lib/ alone is fetched from MICROHS_REPO.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=../spike/toolchain.env
source "$root/spike/toolchain.env"

repo="${1:-}"
if [ -z "$repo" ] || ! git -C "$repo" cat-file -e "$MICROHS_COMMIT^{commit}" 2> /dev/null; then
  repo="$(mktemp -d)"
  trap 'rm -rf "$repo"' EXIT
  git -C "$repo" init -q
  git -C "$repo" remote add origin "$MICROHS_REPO"
  git -C "$repo" fetch -q --depth 1 --filter=blob:none origin "$MICROHS_COMMIT"
  # A sparse checkout of lib/ fetches its files in one go; the script's
  # `git show` would otherwise fetch them one at a time.
  git -C "$repo" sparse-checkout set --no-cone /lib/
  git -C "$repo" checkout -q --detach "$MICROHS_COMMIT"
fi

node "$root/ui/scripts/complete-data.mjs" --microhs "$repo" --check
