#!/usr/bin/env bash
# Every tracked Cargo.toml must be the root workspace or one of its members, so
# clippy, the tests and cargo-deny (which run on the root workspace) see all the
# Rust code. A crate in its own folder outside the workspace, such as a Leptos
# app with its own Cargo.toml, fails here instead of going unchecked.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f Cargo.toml ] || { echo "::error::Rust code found but no root Cargo.toml workspace"; exit 1; }
members="$(cargo metadata --no-deps --locked --format-version 1 |
  python3 -I -c 'import json, os, sys
m = json.load(sys.stdin)
root = m["workspace_root"]
ids = set(m["workspace_members"])
for p in m["packages"]:
    if p["id"] in ids:
        print(os.path.relpath(p["manifest_path"], root))')"
status=0
while IFS= read -r f; do
  [ "$f" = Cargo.toml ] && continue
  if ! grep -qxF -- "$f" <<< "$members"; then
    echo "::error file=$f::$f is not a member of the root workspace, so CI would not check it; add it to [workspace] members"
    status=1
  fi
done < <(git ls-files Cargo.toml '**/Cargo.toml')
[ "$status" = 0 ] && echo "workspace: every Cargo.toml is checked ($(wc -l <<< "$members") members)"
exit "$status"
