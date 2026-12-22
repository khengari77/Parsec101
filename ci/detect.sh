#!/usr/bin/env bash
# Says which parts of the repository exist, so CI jobs for parts that are not
# there yet are skipped (a skipped job counts as passed).
#
# It fails closed:
#  - any git error fails the script (a broken checkout must not switch jobs off)
#  - every part that exists must be listed in ci/required-parts, and every part
#    listed there must exist. So a pull request that adds a part adds its line,
#    and one that moves or deletes a part's marker file fails here instead of
#    quietly skipping that part's job. Removing a part on purpose means removing
#    its line too, which shows in the diff.
#
# Writes name=true|false lines to $GITHUB_OUTPUT, or to stdout outside CI.
set -euo pipefail
shopt -s inherit_errexit
cd "$(dirname "$0")/.."
git rev-parse --is-inside-work-tree > /dev/null

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# has PATHSPEC...: true if any tracked file matches. The CI's own files under
# ci/ don't count. They are filtered here rather than with an exclude pathspec
# (':!ci/'): git 2.54 lists nothing for a literal path plus an exclude, which
# would read as "absent". A git error ends the script (set -e), it never reads
# as "absent".
has() {
  git ls-files -- "$@" > "$tmp/files" || { echo "::error::git ls-files failed" >&2; exit 1; }
  if grep -qv '^ci/' "$tmp/files"; then echo true; else echo false; fi
}

# Each part and the pathspecs whose presence marks it. Plain assignments, so a
# failing `has` stops the script (inside `declare` its status would be lost).
declare -A part
part[rust]=$(has Cargo.toml '**/Cargo.toml')
part[haskell]=$(has '*.hs')
part[microhs]=$(has spike/toolchain.env)
part[nodetests]=$(has '*.test.cjs' '*.test.mjs')
part[app]=$(has '**/Trunk.toml' Trunk.toml)

required=ci/required-parts
mapfile -t listed < <(grep -vE '^[[:space:]]*(#|$)' "$required" | sed 's/[[:space:]]//g' | sort -u)
declare -A is_listed
for name in "${listed[@]}"; do is_listed[$name]=1; done
status=0
for name in "${listed[@]}"; do
  if [ -z "${part[$name]+x}" ]; then
    echo "::error file=$required::unknown part '$name' (known: ${!part[*]})"; status=1
  elif [ "${part[$name]}" != true ]; then
    echo "::error file=$required::part '$name' is listed as required but is missing from the tree; restore it, or remove its line on purpose"; status=1
  fi
done
for name in "${!part[@]}"; do
  if [ "${part[$name]}" = true ] && [ -z "${is_listed[$name]+x}" ]; then
    echo "::error file=$required::part '$name' exists but is not listed; add a line '$name' so CI can't lose it later"; status=1
  fi
done

for name in rust haskell microhs nodetests app; do echo "$name=${part[$name]}"; done > "$tmp/out"
cat "$tmp/out"
if [ -n "${GITHUB_OUTPUT:-}" ]; then cat "$tmp/out" >> "$GITHUB_OUTPUT"; fi
exit "$status"
