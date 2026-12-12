#!/usr/bin/env bash
# Contract tests for stage-docs.sh argument/boundary handling (#23802).
set -euo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
source_script="$(cd "$(dirname "$0")" && pwd)/stage-docs.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/doc/hardware"
cd "$tmp/repo"
git init -q .
git config user.email test@example.invalid
git config user.name test
echo base >doc/hardware/a.md
git add doc/hardware/a.md
git commit -qm base
cp "$source_script" stage-docs.sh

expect_status() {
  local want="$1" label="$2"
  shift 2
  local status=0
  bash stage-docs.sh "$@" >"$tmp/out" 2>&1 || status=$?
  if [[ $status -ne $want ]]; then
    cat "$tmp/out"
    echo "unexpected exit $status (want $want): $label" >&2
    exit 1
  fi
}
expect_status 0 'bare --help' --help
expect_status 1 '--help with junk' --help junk
expect_status 1 'empty PATH' ""
expect_status 1 'nonexistent PATH' no/such/path
# Happy path: dry-run lists a new doc, stages nothing.
echo new >doc/hardware/b.md
expect_status 0 'dry-run new doc' --dry-run
grep -q 'doc/hardware/b.md' "$tmp/out"
if git diff --cached --name-only | grep -q .; then
  echo "dry-run staged files" >&2
  exit 1
fi
expect_status 0 'stage new doc'
git diff --cached --name-only | grep -qx 'doc/hardware/b.md'
echo 'stage-docs tests passed'
