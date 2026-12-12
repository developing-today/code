#!/usr/bin/env bash
# test-publish-fleet.sh — stubbed contract tests for publish-fleet.sh.
# No network, no nix build, no release: a stub git records its argv and
# an empty-exit-0 mktemp shim reproduces the #24179 failure mode.
# Oracle: this script exits 0 with every case PASS.
set -uo pipefail

HERE="$(dirname -- "$(readlink -f -- "${BASH_SOURCE[0]}")")"
TOOL="${TOOL:-$HERE/publish-fleet.sh}"
WORK="$(mktemp -d)" || WORK=""
if [ -z "$WORK" ] || [ ! -d "$WORK" ]; then
  echo "FAIL: mktemp -d did not create a work directory" >&2
  exit 1
fi
trap 'rm -rf "$WORK"' EXIT
fails=0
note() { # note <name> <rc>
  if [ "$2" -eq 0 ]; then echo "PASS $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi
}

mkdir -p "$WORK/bin" "$WORK/shims"
cat >"$WORK/bin/git" <<'SH'
#!/bin/sh
echo "git $*" >>"$GIT_LOG"
case "$*" in
*rev-parse*--show-toplevel*) echo /tmp/fake-root ;;
*rev-parse*) echo 0123456789abcdef0123456789abcdef01234567 ;;
*) exit 0 ;;
esac
SH
chmod +x "$WORK/bin/git"
export GIT_LOG="$WORK/git.log"

# --- empty mktemp -d must fail by name before any worktree/build step ---
printf '#!/bin/sh\nexit 0\n' >"$WORK/shims/mktemp"
chmod +x "$WORK/shims/mktemp"
: >"$GIT_LOG"
out="$(PATH="$WORK/shims:$WORK/bin:$PATH" bash "$TOOL" 2>&1)"
rc=$?
[ "$rc" -ne 0 ]; note "empty-mktemp-exits-nonzero" $?
printf '%s' "$out" | grep -q 'mktemp -d failed creating the work directory'
note "empty-mktemp-fails-by-name" $?
if grep -q 'worktree add' "$GIT_LOG"; then rc=1; else rc=0; fi
note "empty-mktemp-no-worktree-add" $?

# --- argument contract holds without invoking git ---
: >"$GIT_LOG"
out="$(PATH="$WORK/bin:$PATH" bash "$TOOL" --help 2>&1)"
rc=$?
[ "$rc" -eq 0 ] && printf '%s' "$out" | grep -q 'publish-fleet'
note "help-exits-0" $?
PATH="$WORK/bin:$PATH" bash "$TOOL" --bogus >/dev/null 2>&1
[ "$?" -eq 2 ]; note "unknown-flag-is-usage-error" $?
[ ! -s "$GIT_LOG" ]; note "argument-contract-before-git" $?

if [ "$fails" -eq 0 ]; then
  echo "ALL PASS"
  exit 0
fi
echo "$fails case(s) FAILED"
exit 1
