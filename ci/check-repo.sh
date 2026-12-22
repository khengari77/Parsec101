#!/usr/bin/env bash
# Repository hygiene over every tracked file:
#  - no symlinks and no submodules (git modes 120000 and 160000)
#  - no file over MAX_FILE_BYTES (default 1 MiB): build outputs and downloads belong in caches, not git
#  - no binary files: a file with a NUL byte or that isn't valid UTF-8 (judged from
#    the bytes, so a .gitattributes line can't switch this off)
#  - no merge-conflict markers, no CRLF line endings in text files
#  - shell scripts are executable and other files are not
#  - no pipe into `grep -q` in a script with pipefail: grep stops reading at
#    its first match, and the writer then fails with SIGPIPE, so a match can
#    read as a failure. It happens only when the writer writes after grep has
#    exited, which is rare (it failed CI once, in ci/detect.sh).
# Allow a file by adding its path to ci/allowed-binaries.txt, in the same pull request.
set -euo pipefail
cd "$(dirname "$0")/.."
max="${MAX_FILE_BYTES:-1048576}"
allow=ci/allowed-binaries.txt
status=0
fail() { echo "::error file=$1::$2"; status=1; }

while IFS= read -r -d '' entry; do
  # entry is "<mode> <object> <stage>\t<path>" from git ls-files -s
  mode="${entry%% *}"; f="${entry#*$'\t'}"
  case "$mode" in
    120000) fail "$f" "symlink committed"; continue ;;
    160000) fail "$f" "submodule committed"; continue ;;
  esac
  [ -e "$f" ] || continue           # deleted in the working tree
  allowed=false
  if [ -f "$allow" ] && grep -qxF -- "$f" "$allow"; then allowed=true; fi
  size=$(stat -c %s -- "$f")
  if [ "$size" -gt "$max" ] && [ "$allowed" = false ]; then
    fail "$f" "file is $size bytes, over the $max-byte limit"
  fi
  if LC_ALL=C grep -qaP '\x00' -- "$f" || ! iconv -f UTF-8 -t UTF-8 -- "$f" > /dev/null 2>&1; then
    [ "$allowed" = false ] && fail "$f" "binary file committed (NUL bytes or not UTF-8)"
    continue
  fi
  if grep -nE '^(<<<<<<< |>>>>>>> |=======$)' -- "$f" >/dev/null; then
    fail "$f" "merge-conflict marker"
  fi
  if grep -q $'\r' -- "$f"; then fail "$f" "CRLF line endings"; fi
  if [[ "$f" == *.sh ]] && grep -q pipefail -- "$f"; then
    while IFS= read -r hit; do
      fail "$f" "line ${hit%%:*}: a pipe into grep -q under pipefail can fail on a match (SIGPIPE); give grep a file, a here-string or a lookup"
    done < <(grep -nE '\|[[:space:]]*grep[[:space:]]+(-[a-zA-Z]*q|--quiet)' -- "$f" || true)
  fi
  case "$f" in
    *.sh) [ "$mode" = 100755 ] || fail "$f" "shell script is not executable (git update-index --chmod=+x)" ;;
    *) if [ "$mode" = 100755 ] && ! cmp -s -n 2 -- "$f" <(printf '#!'); then
         fail "$f" "executable bit on a file with no #! line"
       fi ;;
  esac
done < <(git ls-files -s -z)
[ "$status" = 0 ] && echo "repository hygiene: ok ($(git ls-files | wc -l) files)"
exit "$status"
