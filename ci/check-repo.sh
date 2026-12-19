#!/usr/bin/env bash
# Repository hygiene over every tracked file:
#  - no file over MAX_FILE_BYTES (default 1 MiB): build outputs and downloads belong in caches, not git
#  - no binary files (wasm, archives, executables, images not on the allow list)
#  - no merge-conflict markers, no CRLF line endings in text files
#  - shell scripts are executable and other files are not
# Allow a file by adding its path to ci/allowed-binaries.txt, in the same pull request.
set -euo pipefail
cd "$(dirname "$0")/.."
max="${MAX_FILE_BYTES:-1048576}"
allow=ci/allowed-binaries.txt
status=0
fail() { echo "::error file=$1::$2"; status=1; }

while IFS= read -r -d '' f; do
  [ -f "$f" ] || continue           # deleted in the working tree, or a submodule
  [ -L "$f" ] && { fail "$f" "symlink committed"; continue; }
  size=$(stat -c %s "$f")
  allowed=false
  if [ -f "$allow" ] && grep -qxF -- "$f" "$allow"; then allowed=true; fi
  if [ "$size" -gt "$max" ] && [ "$allowed" = false ]; then
    fail "$f" "file is $size bytes, over the $max-byte limit"
  fi
  # git's own text/binary detection (numstat prints "-" for binary files)
  if [ "$(git diff --no-index --numstat /dev/null "$f" 2>/dev/null | cut -f1)" = "-" ]; then
    [ "$allowed" = false ] && fail "$f" "binary file committed"
    continue
  fi
  if grep -nE '^(<<<<<<< |>>>>>>> |=======$)' -- "$f" >/dev/null; then
    fail "$f" "merge-conflict marker"
  fi
  if grep -q $'\r' -- "$f"; then fail "$f" "CRLF line endings"; fi
  mode=$(git ls-files -s -- "$f" | cut -d' ' -f1)
  case "$f" in
    *.sh) [ "$mode" = 100755 ] || fail "$f" "shell script is not executable (git update-index --chmod=+x)" ;;
    *) if [ "$mode" = 100755 ] && ! head -c2 -- "$f" | grep -q '#!'; then
         fail "$f" "executable bit on a file with no #! line"
       fi ;;
  esac
done < <(git ls-files -z)
[ "$status" = 0 ] && echo "repository hygiene: ok ($(git ls-files | wc -l) files)"
exit "$status"
