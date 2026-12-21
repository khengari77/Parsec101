#!/usr/bin/env bash
# runtime/worker/guard.js lexes user modules as MicroHs does, by a hand port of
# MicroHs's lexer. Fails when a file it ports, at the pinned MICROHS_COMMIT, no
# longer has the sha256 in runtime/worker/guard-lexer.sha256: the pin moved and
# the port has to be re-checked (that file says what to look at).
# Usage: ci/check-guard-lexer.sh [MICROHS_CLONE]
#   MICROHS_CLONE: a clone with the pinned commit in it, such as the MicroHs
#   job's $DEPS/MicroHs after a build from the pins. Without one, or when it
#   lacks the commit, only those files are fetched from MICROHS_REPO.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=../spike/toolchain.env
source "$root/spike/toolchain.env"
sums=runtime/worker/guard-lexer.sha256

repo="${1:-}"
if [ -z "$repo" ] || ! git -C "$repo" cat-file -e "$MICROHS_COMMIT^{commit}" 2> /dev/null; then
  repo="$(mktemp -d)"
  trap 'rm -rf "$repo"' EXIT
  git -C "$repo" init -q
  git -C "$repo" remote add origin "$MICROHS_REPO"
  # No blobs: git show fetches just the files below.
  git -C "$repo" fetch -q --depth 1 --filter=blob:none origin "$MICROHS_COMMIT"
fi

status=0
n=0
while read -r want path; do
  case "$want" in '' | '#'*) continue ;; esac
  n=$((n + 1))
  if ! got="$(git -C "$repo" show "$MICROHS_COMMIT:$path" | sha256sum | cut -d' ' -f1)"; then
    echo "::error file=$sums::$path is not in MicroHs $MICROHS_COMMIT: re-check runtime/worker/guard.js against where its code went"
    status=1
  elif [ "$got" != "$want" ]; then
    echo "::error file=$sums::$path changed at MicroHs $MICROHS_COMMIT (sha256 $got): port the change to runtime/worker/guard.js, then update the hash (see $sums)"
    status=1
  fi
done < "$root/$sums"
if [ "$n" -eq 0 ]; then echo "::error file=$sums::no hashes in it"; status=1; fi
[ "$status" -eq 0 ] && echo "the guard's lexer port matches MicroHs $MICROHS_COMMIT ($n files)"
exit "$status"
