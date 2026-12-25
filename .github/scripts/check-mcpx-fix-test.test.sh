#!/usr/bin/env bash
# Contract tests for check-mcpx-fix-test.sh (#1969): the guard fails a
# fix PR touching pkgs/mcpx/** that carries no test and no attested
# `No test: <reason>`, and passes every other shape.
set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/check-mcpx-fix-test.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# run_case <name> <title> <linked-bug> <body> <file>...
# Writes the case inputs, runs the guard, leaves rc in $RC and the
# guard output in $TMP/out.
run_case() {
  local name="$1" title="$2" linked="$3" body="$4"
  shift 4
  printf '%s' "$body" >"$TMP/$name.body"
  : >"$TMP/$name.files"
  local f
  for f in "$@"; do echo "$f" >>"$TMP/$name.files"; done
  RC=0
  bash "$SCRIPT" --title "$title" --body-file "$TMP/$name.body" \
    --files-file "$TMP/$name.files" --linked-bug "$linked" \
    >"$TMP/out" 2>&1 || RC=$?
}

expect_fail() { # expect_fail <name>
  if [ "$RC" -eq 0 ]; then
    echo "FAIL: $1 should have failed the guard" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $1 fails"
}

expect_pass() { # expect_pass <name>
  if [ "$RC" -ne 0 ]; then
    echo "FAIL: $1 should have passed the guard" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $1 passes"
}

# 1. Fix title + mcpx production file + no test + no `No test:` -> fail.
run_case barefix "fix(mcpx): stop the daemon leaking sockets" false "" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "fix title, no test"

# 2. Same PR with an attested skip -> pass, and the reason is visible.
run_case attested "fix(mcpx): stop the daemon leaking sockets" false \
  "No test: the leak only reproduces under the nightly stress harness" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_pass "fix title with a No test reason"
grep -q "No test: the leak only reproduces under the nightly stress harness" "$TMP/out"
echo "pass: No test reason is echoed in the check output"

# 3. `No test:` with an EMPTY reason is not an attestation -> fail.
run_case emptyreason "fix(mcpx): stop the daemon leaking sockets" false \
  "No test:" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "fix title, empty No test reason"

# 4. Fix title + a Go regression test in the same PR -> pass.
run_case gotest "fix(mcpx): stop the daemon leaking sockets" false "" \
  "pkgs/mcpx/internal/daemon/registry.go" \
  "pkgs/mcpx/internal/daemon/registry_test.go"
expect_pass "fix title with a *_test.go change"

# 5. Fix title + a TypeScript test in the same PR -> pass.
run_case tstest "fix: plugin drops the session on exec" false "" \
  "pkgs/mcpx/plugin/opencode/v2/tools.ts" \
  "pkgs/mcpx/plugin/opencode/v2/tools.test.ts"
expect_pass "fix title with a *.test.ts change"

# 6. Non-fix PR touching mcpx, no test -> pass.
run_case docs "docs(mcpx): document the registry" false "" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_pass "non-fix mcpx PR"

# 7. Fix title but nothing under pkgs/mcpx/ -> pass (out of scope).
run_case otherpkg "fix(id): reject out-of-range dates" false "" \
  "pkgs/id/src/web/dates.rs"
expect_pass "fix PR outside pkgs/mcpx"

# 8. Plain title, but the body links a bug issue (workflow resolved
#    the label) and there is no test -> fail.
run_case linkedbug "mcpx: stop the daemon leaking sockets" true \
  "Fixes #4242" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "bug-issue link, no test"

# 9. Same shape without the bug label on the linked issue -> pass.
run_case linkedfeature "mcpx: stop the daemon leaking sockets" false \
  "Fixes #4242" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_pass "non-bug issue link"

# 10. A test file OUTSIDE pkgs/mcpx/ does not satisfy an mcpx fix.
run_case outsidetest "fix(mcpx): stop the daemon leaking sockets" false "" \
  "pkgs/mcpx/internal/daemon/registry.go" \
  "pkgs/id/tests/registry_test.go"
expect_fail "test change outside pkgs/mcpx"

# 11. Argument contract (#23736): misshapen invocations are usage
#     errors (exit 2), never a silent pass or an unbound crash.
expect_usage() { # expect_usage <name> <args...>
  local name="$1"
  shift
  RC=0
  bash "$SCRIPT" "$@" >"$TMP/out" 2>&1 || RC=$?
  if [ "$RC" -ne 2 ]; then
    echo "FAIL: $name should exit 2 (got $RC)" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $name is a usage error"
}
printf 'pkgs/mcpx/internal/daemon/registry.go\n' >"$TMP/usage.files"
printf 'Fixes #4242\n' >"$TMP/usage.body"
expect_usage "flag with no value" --title
expect_usage "linked-bug yes" --title "mcpx: x" --body-file "$TMP/usage.body" \
  --files-file "$TMP/usage.files" --linked-bug yes
expect_usage "missing body file" --title "mcpx: x" \
  --body-file "$TMP/no-such-body" --files-file "$TMP/usage.files"
mkfifo "$TMP/usage.fifo"
expect_usage "FIFO body file" --title "mcpx: x" \
  --body-file "$TMP/usage.fifo" --files-file "$TMP/usage.files"
printf 'README.md\n' >"$TMP/usage2.files"
expect_usage "duplicate files-file" --title "fix: x" \
  --files-file "$TMP/usage.files" --files-file "$TMP/usage2.files"

# 12. Required inputs (#23780): missing/blank title, missing
#     body-file, and an empty files list fail open if accepted.
expect_usage "missing title" --body-file "$TMP/usage.body" \
  --files-file "$TMP/usage.files"
expect_usage "empty title" --title "" --body-file "$TMP/usage.body" \
  --files-file "$TMP/usage.files"
expect_usage "blank title" --title "   " --body-file "$TMP/usage.body" \
  --files-file "$TMP/usage.files"
expect_usage "missing body-file" --title "fix: x" \
  --files-file "$TMP/usage.files"
: >"$TMP/empty.files"
expect_usage "empty files-file" --title "fix: x" \
  --body-file "$TMP/usage.body" --files-file "$TMP/empty.files"
printf '\n  \n' >"$TMP/blank.files"
expect_usage "all-blank files-file" --title "fix: x" \
  --body-file "$TMP/usage.body" --files-file "$TMP/blank.files"

# 13. Fail-open seams (#23947): quoted attestation, padded paths,
#     and a tab after `fix` must not slip the guard.
run_case fenced-attestation "fix: stop the daemon leaking sockets" false \
  "$(printf '```\nNo test: example only\n```')" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "No test attestation inside a fenced code block (#23947)"

run_case html-comment-attestation "fix: stop the daemon leaking sockets" false \
  "$(printf '<!--\nNo test: commented out\n-->')" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "No test attestation inside an HTML comment (#23947)"

run_case indented-attestation "fix: stop the daemon leaking sockets" false \
  "    No test: indented code block" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "No test attestation in an indented code block (#23947)"

run_case padded-path "fix: stop the daemon leaking sockets" false "" \
  " pkgs/mcpx/internal/daemon/registry.go"
expect_fail "padded changed-file path still in scope (#23947)"

run_case tab-after-fix "$(printf 'fix\t(mcpx): stop the daemon leaking sockets')" false "" \
  "pkgs/mcpx/internal/daemon/registry.go"
expect_fail "tab after fix still a fix title (#23947)"

# 14. Newline forging (#24257): caller values echoed in ::error::
#     lines are %q-quoted, so a newline-bearing argument cannot
#     forge a workflow-command annotation at column 0. Oracle: each
#     case exits 2 and no output line is exactly ::error::FORGED.
expect_no_forge() { # expect_no_forge <name> <args...>
  local name="$1"
  shift
  RC=0
  bash "$SCRIPT" "$@" >"$TMP/out" 2>&1 || RC=$?
  if [ "$RC" -ne 2 ]; then
    echo "FAIL: $name should exit 2 (got $RC)" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  if grep -qx '::error::FORGED' "$TMP/out"; then
    echo "FAIL: $name forged an ::error:: line" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $name cannot forge an ::error:: line"
}
expect_no_forge "newline unknown argument" $'--bogus\n::error::FORGED'
expect_no_forge "newline body-file" --title 'fix: x' \
  --body-file $'/tmp/nope\n::error::FORGED' --files-file "$TMP/usage.files"
expect_no_forge "newline linked-bug" --title 'fix: x' \
  --body-file "$TMP/usage.body" --files-file "$TMP/usage.files" \
  --linked-bug $'yes\n::error::FORGED'
FORGE_FILES="$TMP/"$'blank\n::error::FORGED'
printf '\n  \n' >"$FORGE_FILES"
expect_no_forge "newline files-file" --title 'fix: x' \
  --body-file "$TMP/usage.body" --files-file "$FORGE_FILES"

echo "check-mcpx-fix-test.test.sh: all contract tests passed"
