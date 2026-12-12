#!/usr/bin/env bash
# Contract tests for stage-docs.sh (#23809): empty/nonexistent/magic
# PATH and help-junk are usage errors; normal dry-run still works.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/stage-docs.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
failures=0
note_fail() { echo "FAIL: $1"; failures=$((failures + 1)); }

repo="$TMP/repo"
mkdir -p "$repo/doc/hardware"
cd "$repo"
git init -q
git config user.email test@example.com
git config user.name test
echo hi >doc/hardware/a.md
echo x >ai-crawler-site-access-table.md
git add -A
git commit -qm init
echo new >doc/hardware/new.md

expect_rc() { # expect_rc <rc> <label> [args...]
  local want="$1" label="$2"
  shift 2
  local rc=0
  bash "$CHECK" "$@" >"$TMP/out" 2>&1 || rc=$?
  if [ "$rc" -eq "$want" ]; then echo "ok: $label (exit $rc)"; else
    note_fail "$label should exit $want (got $rc)"; cat "$TMP/out"
  fi
}

expect_rc 0 "dry-run default scope" --dry-run
grep -q 'doc/hardware/new.md' "$TMP/out" || note_fail "dry-run should list the new doc"
expect_rc 0 "dry-run explicit path" --dry-run doc/hardware
expect_rc 0 "help alone" --help
expect_rc 1 "empty PATH" --dry-run ''
expect_rc 1 "nonexistent PATH" --dry-run nonexistent-xyz
expect_rc 1 "pathspec magic PATH" --dry-run ':(exclude)doc/hardware'
expect_rc 1 "glob PATH" --dry-run 'doc/*'
expect_rc 1 "help with junk" --help --bogus
expect_rc 1 "dry-run plus help" --dry-run --help
# Nothing was staged by any of the above.
if [ -n "$(git diff --cached --name-only)" ]; then
  note_fail "dry-run/usage paths must not stage anything"
fi

if [ "$failures" -ne 0 ]; then
  echo "stage-docs.test: $failures failure(s)"
  exit 1
fi
echo "stage-docs.test: OK"
