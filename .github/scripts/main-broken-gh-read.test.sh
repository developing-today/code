#!/usr/bin/env bash
# Oracle: a stateful fake gh emits the observed installation-rate-limit 403
# before returning fixed JSON. A read helper must recover, bound retries,
# and leave unrelated authorization failures untouched.
set -euo pipefail

if [ "$#" -ne 0 ]; then
  echo "usage: main-broken-gh-read.test.sh (no arguments)" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/main-broken-gh-read.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/bin"

cat >"$TMP/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$FAKE_GH_INVOCATIONS"
if [ "${1:-}" = issue ] && [ "${2:-}" = list ]; then
  printf '[]\n'
  exit 0
fi
if [ "${1:-}" = pr ] && [ "${2:-}" = list ]; then
  printf '[]\n'
  exit 0
fi
[ "${1:-}" = api ] || { echo "fake gh: expected a read-only command" >&2; exit 2; }
count=0
[ ! -f "$FAKE_GH_CALLS" ] || count="$(cat "$FAKE_GH_CALLS")"
count=$((count + 1))
printf '%s\n' "$count" >"$FAKE_GH_CALLS"
case "$FAKE_GH_MODE" in
  binary)
    printf 'before\000after\n'
    ;;
  rate-once)
    if [ "$count" -eq 1 ]; then
      echo 'gh: API rate limit exceeded for installation (HTTP 403)' >&2
      exit 1
    fi
    printf '{"name":"mcpx"}\n'
    ;;
  rate-always)
    echo 'gh: API rate limit exceeded for installation (HTTP 403)' >&2
    exit 1
    ;;
  permission)
    echo 'gh: Resource not accessible by integration (HTTP 403)' >&2
    exit 1
    ;;
  *)
    echo "fake gh: unknown mode: $FAKE_GH_MODE" >&2
    exit 2
    ;;
esac
GH
cat >"$TMP/bin/sleep" <<'SLEEP'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$1" >>"$FAKE_GH_SLEEPS"
SLEEP
chmod +x "$TMP/bin/gh" "$TMP/bin/sleep"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

reset() {
  rm -f "$TMP/calls" "$TMP/sleeps" "$TMP/invocations"
  export FAKE_GH_INVOCATIONS="$TMP/invocations"
  export FAKE_GH_CALLS="$TMP/calls"
  export FAKE_GH_SLEEPS="$TMP/sleeps"
  export PATH="$TMP/bin:$PATH"
}

# A transient rate limit matches the failing run's exact response and then
# returns the known response; expected oracle is successful JSON after 2 calls.
reset
export FAKE_GH_MODE=rate-once
result="$(main_broken_gh_read api repos/developing-today/code/actions/runs/123)" ||
  fail "transient installation rate limit should recover"
[ "$result" = '{"name":"mcpx"}' ] || fail "successful response must be preserved"
[ "$(cat "$FAKE_GH_CALLS")" -eq 2 ] || fail "transient rate limit should retry once"
[ "$(wc -l <"$FAKE_GH_SLEEPS")" -eq 1 ] || fail "retry should back off once"

# A persistent rate limit remains a failure after a finite retry budget.
reset
export FAKE_GH_MODE=rate-always
set +e
main_broken_gh_read api repos/developing-today/code/actions/runs/123 >/dev/null 2>"$TMP/persistent.err"
status=$?
set -e
[ "$status" -ne 0 ] || fail "persistent rate limit must remain a failure"
[ "$(cat "$FAKE_GH_CALLS")" -eq 4 ] || fail "persistent rate limit must stop at the bounded attempt count"
[ "$(wc -l <"$FAKE_GH_SLEEPS")" -eq 3 ] || fail "persistent rate limit should sleep only between attempts"
grep -Fq 'API rate limit exceeded for installation' "$TMP/persistent.err" ||
  fail "persistent failure must retain the GitHub diagnostic"

# An unrelated permission 403 is not transient and must not be retried.
reset
export FAKE_GH_MODE=permission
set +e
main_broken_gh_read api repos/developing-today/code/actions/runs/123 >/dev/null 2>"$TMP/permission.err"
status=$?
set -e
[ "$status" -ne 0 ] || fail "permission failure must remain a failure"
[ "$(cat "$FAKE_GH_CALLS")" -eq 1 ] || fail "permission failure must not be retried"
grep -Fq 'Resource not accessible by integration' "$TMP/permission.err" ||
  fail "permission failure must retain the original diagnostic"

# Job-log downloads can be binary; the helper must stream bytes without
# command-substitution truncation.
reset
export FAKE_GH_MODE=binary
main_broken_gh_read api repos/developing-today/code/actions/jobs/123/logs >"$TMP/log.bin"
printf 'before\000after\n' >"$TMP/expected.bin"
cmp -s "$TMP/log.bin" "$TMP/expected.bin" || fail "binary response bytes must be preserved"

# Supported issue/pr list reads pass through, but a write is rejected before
# invoking gh so it can never be replayed by this helper.
reset
export FAKE_GH_MODE=permission
result="$(main_broken_gh_read issue list --repo developing-today/code)" ||
  fail "issue-list read should pass through"
[ "$result" = '[]' ] || fail "issue-list response must be preserved"
[ ! -f "$FAKE_GH_CALLS" ] || fail "list reads do not use the API retry fixture"
# Oracle: every forbidden spelling returns usage status 2 and leaves the
# invocation marker absent (the fake CLI records every invocation, not just API).
assert_refused() {
  reset
  local status
  set +e
  main_broken_gh_read "$@" >/dev/null 2>"$TMP/refused.err"
  status=$?
  set -e
  [ "$status" -eq 2 ] || fail "write spelling must be rejected: $*"
  [ ! -f "$FAKE_GH_INVOCATIONS" ] || fail "write spelling invoked gh: $*"
}
assert_refused issue edit 123 --repo developing-today/code --add-label test
grep -Fq 'only gh api (GET), gh issue list, and gh pr list are read-only' "$TMP/refused.err" ||
  fail "write rejection should explain the read-only contract"

# Cover separate-value, short attached-value, and long equals-value forms.
assert_refused api repos/developing-today/code/issues -X POST
assert_refused api repos/developing-today/code/issues -XPOST
assert_refused api repos/developing-today/code/issues --method POST
assert_refused api repos/developing-today/code/issues --method=POST
assert_refused api repos/developing-today/code/issues -f title=duplicate
assert_refused api repos/developing-today/code/issues -ftitle=duplicate
assert_refused api repos/developing-today/code/issues --field title=duplicate
assert_refused api repos/developing-today/code/issues --field=title=duplicate
assert_refused api repos/developing-today/code/issues -F title=duplicate
assert_refused api repos/developing-today/code/issues -Ftitle=duplicate
assert_refused api repos/developing-today/code/issues --raw-field title=duplicate
assert_refused api repos/developing-today/code/issues --raw-field=title=duplicate
assert_refused api repos/developing-today/code/issues --input body.json
assert_refused api repos/developing-today/code/issues --input=body.json

WATCHER_YML="$SCRIPT_DIR/../workflows/main-broken.yml"
FIND_EXISTING="$SCRIPT_DIR/main-broken-find-existing.sh"
BUDGET="$SCRIPT_DIR/main-broken-budget.sh"
grep -Fq 'run_json=$(main_broken_gh_read api "repos/$GH_REPO/actions/runs/$RUN_ID")' "$WATCHER_YML" ||
  fail "identify must use the retrying read helper for the failing run lookup"
grep -Fq 'failing=$(main_broken_gh_read api' "$WATCHER_YML" ||
  fail "identify must use the retrying read helper for the failing-jobs lookup"
[ "$(grep -Fc 'source .github/scripts/main-broken-gh-read.sh' "$WATCHER_YML")" -eq 4 ] ||
  fail "each workflow job step using read calls must source the helper"
grep -Fq 'source "${BASH_SOURCE[0]%/*}/main-broken-gh-read.sh"' "$FIND_EXISTING" ||
  fail "dedup helper must source the read retry function"
grep -Fq 'source "${BASH_SOURCE[0]%/*}/main-broken-gh-read.sh"' "$BUDGET" ||
  fail "budget helper must source the read retry function"
for file in "$WATCHER_YML" "$FIND_EXISTING" "$BUDGET"; do
  if grep -Eq '^[[:space:]]*gh (api|issue list|pr list)([[:space:]]|$)' "$file"; then
    fail "all read-only GitHub calls in $file must use main_broken_gh_read"
  fi
done

echo 'PASS: main-broken read retries rate limits, stays bounded, and preserves other 403 failures'
