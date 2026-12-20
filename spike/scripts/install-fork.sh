#!/usr/bin/env bash
# Install the repository's parsec fork (parsec-traced/) into MicroHs's
# ~/.mcabal, and record a hash of the files it was installed from in
# ~/.mcabal/parsec-traced.sha. build-web.sh checks that hash, so a web build
# never embeds a stale copy of the fork after parsec-traced/ changes.
# Usage: scripts/install-fork.sh WORK_DIR   install (WORK_DIR holds the copy)
#        scripts/install-fork.sh --hash     print the hash of parsec-traced/ now
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
fork="$here/../parsec-traced"
stamp="$HOME/.mcabal/parsec-traced.sha"

fork_hash() { # the paths and contents of the fork's files, build output left out
  (cd "$fork" &&
    find . -type f ! -path './dist/*' ! -path './dist-newstyle/*' -print0 |
    LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1)
}

if [ "${1:-}" = --hash ]; then fork_hash; exit 0; fi
work="${1:?usage: install-fork.sh WORK_DIR | --hash}"
export PATH="$HOME/.mcabal/bin:$PATH"
mkdir -p "$work"; cd "$work"
# A copy, so the build never writes into the checkout.
rm -rf parsec-traced; cp -r "$fork" parsec-traced
(cd parsec-traced && mcabal install)
fork_hash > "$stamp"
echo "installed parsec-traced $(cat "$stamp")"
