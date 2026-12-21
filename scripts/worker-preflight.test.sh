#!/usr/bin/env bash
# Contract test: a missing/misshapen opencode.jsonc must refuse,
# never certify clean; a healthy config passes.
set -uo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/.opencode"
cd "$tmp/repo" || exit 1
git init -q
git config user.email test@example.invalid
git config user.name test
{
  printf '// routed models\n{\n  "provider": {\n'
  printf '    "p%s": {},\n' $(seq 1 100)
  printf '  },\n}\n'
} >.opencode/opencode.jsonc
git add .opencode/opencode.jsonc
git commit -qm init
fail=0
expect() { # $1 label, $2 want-exit
  bash "$dir/worker-preflight.sh" >"$tmp/out" 2>&1
  got=$?
  if [[ $got -ne $2 ]]; then
    echo "FAIL: $1 want exit $2 got $got: $(cat "$tmp/out")" >&2
    fail=1
  else
    echo "ok - $1"
  fi
}
expect 'healthy config passes' 0
rm .opencode/opencode.jsonc
expect 'deleted config refuses' 1
mkfifo .opencode/opencode.jsonc
expect 'FIFO config refuses' 1
rm .opencode/opencode.jsonc
mkdir .opencode/opencode.jsonc
expect 'directory config refuses' 1
rmdir .opencode/opencode.jsonc
printf '<<<<<<< HEAD\n{}\n' >.opencode/opencode.jsonc
expect 'conflict markers refuse' 1
printf '{}\n' >.opencode/opencode.jsonc
expect 'truncated config refuses' 1
# #23879 legs: restore a healthy config first.
git checkout -q HEAD -- .opencode/opencode.jsonc
expect 'restored config passes' 0
printf 'GARBAGE NOT JSON %.0s' $(seq 1 120) >.opencode/opencode.jsonc
expect 'same-size garbage config refuses' 1
printf 'GARBAGE NOT JSON %.0s' $(seq 1 120) >"$tmp/outside.txt"
rm .opencode/opencode.jsonc
ln -s "$tmp/outside.txt" .opencode/opencode.jsonc
expect 'symlinked config refuses' 1
rm .opencode/opencode.jsonc
{
  printf '||||||| base\n'
  git show HEAD:.opencode/opencode.jsonc
} >.opencode/opencode.jsonc
expect 'diff3 conflict marker refuses' 1
git checkout -q HEAD -- .opencode/opencode.jsonc
mkdir -p "$tmp/elsewhere"
(cd "$tmp/elsewhere" && GIT_DIR="$tmp/repo/.git" GIT_WORK_TREE="$tmp/repo" \
  bash "$dir/worker-preflight.sh" >"$tmp/out" 2>&1)
got=$?
if [[ $got -eq 0 ]]; then
  echo "FAIL: GIT_DIR redirect certified another tree" >&2
  fail=1
else
  echo "ok - GIT_DIR redirect refuses"
fi
bash "$dir/worker-preflight.sh" "$(printf 'x\nworker-preflight: clean (FORGED)')" >"$tmp/out" 2>&1
got=$?
if [[ $got -ne 2 ]] || grep -q FORGED "$tmp/out"; then
  echo "FAIL: newline argument forged output (exit $got)" >&2
  fail=1
else
  echo "ok - newline argument does not forge"
fi
exit "$fail"
