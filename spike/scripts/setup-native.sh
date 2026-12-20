#!/usr/bin/env bash
# Issues #1 and #2: build native MicroHs at the pinned commit, install it with
# base into ~/.mcabal, then install the pinned Hackage packages, our parsec fork
# (parsec-traced, from this repository), and the emsdk.
# Usage: scripts/setup-native.sh DEPS_DIR
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
source "$here/toolchain.env"
deps="${1:?usage: setup-native.sh DEPS_DIR}"
mkdir -p "$deps"; cd "$deps"
export PATH="$HOME/.mcabal/bin:$PATH"

# MicroHs
[ -d MicroHs ] || git clone "$MICROHS_REPO" MicroHs
git -C MicroHs checkout -q "$MICROHS_COMMIT"
make -C MicroHs -j"$(nproc)" bin/mhs bin/mcabal libexec/cpphs
make -C MicroHs install

# Hackage packages (Stackage is unreachable here, so no `mcabal update`)
mkdir -p hackage
for pv in $HACKAGE_PKGS; do
  tgz="hackage/$pv.tar.gz"
  [ -f "$tgz" ] || curl -sfL -o "$tgz" "https://hackage.haskell.org/package/$pv/$pv.tar.gz"
  var="SHA256_$(echo "$pv" | tr '.-' '__')"
  echo "${!var}  $tgz" | sha256sum -c --quiet
  rm -rf "hackage/$pv"; tar -C hackage -xzf "$tgz"
  (cd "hackage/$pv" && mcabal install)
done

# parsec: the repository's fork, copied so the build never writes into the checkout
rm -rf parsec-traced; cp -r "$here/../parsec-traced" parsec-traced
(cd parsec-traced && mcabal install)

# canvhs, only for the stock web build
[ -d canvhs ] || git clone "$CANVHS_REPO" canvhs
git -C canvhs checkout -q "$CANVHS_COMMIT"
(cd canvhs && mcabal install)

# emsdk
[ -d emsdk ] || git clone https://github.com/emscripten-core/emsdk.git emsdk
git -C emsdk checkout -q "$EMSDK_COMMIT"
(cd emsdk && ./emsdk install "$EMSDK_VERSION" && ./emsdk activate "$EMSDK_VERSION")
mhs -L
