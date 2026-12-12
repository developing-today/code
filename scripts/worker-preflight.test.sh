#!/usr/bin/env bash
# Contract test: a missing/misshapen opencode.jsonc must refuse,
# never certify clean; a healthy config passes.
set -uo pipefail
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/.opencode"
cd "$tmp/repo" || exit 1
git init -q
git config user.email test@example.invalid
git config user.name test
printf '{"provider":{}}\n%.0s' $(seq 1 100) >.opencode/opencode.jsonc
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
exit "$fail"
