#!/usr/bin/env bash
# Contract tests for ci-queue-snapshot.sh (#2605): the post-change
# measurement harness for the hosted-runner queue saturation issue.
# Oracle: golden corpus — fixed fixture JSON implies exact summary lines.
# Usage: ci-queue-snapshot.test.sh (no arguments).
set -euo pipefail
[[ $# == 0 ]] || {
  echo 'No arguments accepted' >&2
  exit 2
}
SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/ci-queue-snapshot.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# Fixture: 3 queued (2 stale 2026-11-11 pull_request, 1 fresh 2026-11-23 push)
# plus 2 in_progress fresh push runs picked up within minutes.
cat >"$TMP/queued.json" <<'EOF'
{"total_count": 3, "workflow_runs": [
  {"id": 43098034286, "name": "mcpx test", "event": "pull_request", "created_at": "2026-11-11T20:46:35Z", "head_branch": "fix/old"},
  {"id": 43097944766, "name": "scripts-test", "event": "push", "created_at": "2026-11-11T20:45:36Z", "head_branch": "main"},
  {"id": 45110000001, "name": "fleet-smoke", "event": "push", "created_at": "2026-11-23T04:20:00Z", "head_branch": "main"}
]}
EOF
cat >"$TMP/in_progress.json" <<'EOF'
{"total_count": 2, "workflow_runs": [
  {"id": 45112231022, "name": "fleet-smoke", "event": "push", "created_at": "2026-11-23T04:30:12Z", "head_branch": "main"},
  {"id": 45111956255, "name": "fleet-smoke", "event": "push", "created_at": "2026-11-23T04:27:28Z", "head_branch": "main"}
]}
EOF

out="$(bash "$SCRIPT" --queued-json "$TMP/queued.json" --in-progress-json "$TMP/in_progress.json" --now "2026-11-23T04:35:00Z")"
echo "$out" | grep -q "ci-queue-snapshot: queued_total=3 in_progress_total=2"
echo "pass: totals line"
echo "$out" | grep -q "ci-queue-snapshot: queued_by_event pull_request=1 push=2"
echo "pass: queued by event"
echo "$out" | grep -q "ci-queue-snapshot: oldest_queued id=43097944766 created=2026-11-11T20:45:36Z"
echo "pass: oldest queued"
echo "$out" | grep -q "ci-queue-snapshot: fresh_in_progress=2"
echo "pass: fresh in_progress counted"
echo "$out" | grep -q "ci-queue-snapshot: stale_queued_older_than_24h=2"
echo "pass: stale queued counted"

# Strict argument contract: unknown flag is usage exit 2 naming the offender.
if bash "$SCRIPT" --bogus-flag 2>"$TMP/err"; then
  echo "FAIL: unknown flag should exit non-zero" >&2
  exit 1
fi
grep -q "bogus-flag" "$TMP/err"
echo "pass: unknown flag rejected"

# Stray positional is the same event.
if bash "$SCRIPT" stray 2>"$TMP/err2"; then
  echo "FAIL: stray positional should exit non-zero" >&2
  exit 1
fi
grep -q "stray" "$TMP/err2"
echo "pass: stray positional rejected"

# Duplicate options are usage errors, never a silent overwrite of the
# earlier snapshot; misshapen JSON is a named input error (exit 1),
# never a raw jq/date failure.
expect_reject() {
  local name="$1" want_rc="$2" needle="$3"
  shift 3
  local rc=0
  bash "$SCRIPT" "$@" >"$TMP/$name.out" 2>"$TMP/$name.err" || rc=$?
  if [[ $rc -ne $want_rc ]] || ! grep -q "$needle" "$TMP/$name.err"; then
    echo "FAIL: $name expected exit $want_rc naming '$needle', got $rc" >&2
    cat "$TMP/$name.out" "$TMP/$name.err" >&2
    exit 1
  fi
  echo "pass: $name rejected"
}
expect_reject duplicate-queued 2 "may only be specified once" \
  --queued-json "$TMP/missing.json" --queued-json "$TMP/queued.json" \
  --in-progress-json "$TMP/in_progress.json"
expect_reject duplicate-now 2 "may only be specified once" \
  --queued-json "$TMP/queued.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z" --now=2026-11-23T04:35:00Z
printf '%s' '{"total_count": 5}' >"$TMP/no-runs.json"
expect_reject missing-workflow-runs 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/no-runs.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' 'null' >"$TMP/null.json"
expect_reject null-document 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/queued.json" --in-progress-json "$TMP/null.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":1,"event":"push","created_at":"bad"}]}' >"$TMP/bad-created.json"
expect_reject malformed-created-at 1 "invalid created_at" \
  --queued-json "$TMP/bad-created.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
expect_reject malformed-now 2 "invalid --now value" \
  --queued-json "$TMP/queued.json" --in-progress-json "$TMP/in_progress.json" \
  --now garbage

# Boundary hardening: natural-language/future timestamps, forged
# output lines via event/id, --help with junk, malformed --repo.
printf '%s' '{"workflow_runs":[{"id":1,"event":"push","created_at":"tomorrow"}]}' >"$TMP/natural.json"
expect_reject natural-language-created-at 1 "invalid created_at" \
  --queued-json "$TMP/natural.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":1,"event":"push","created_at":"2027-01-01T00:00:00Z"}]}' >"$TMP/future.json"
expect_reject future-created-at 1 "in the future" \
  --queued-json "$TMP/future.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":1,"event":"push\nci-queue-snapshot: stale_queued_older_than_24h=0","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/inject.json"
expect_reject event-output-injection 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/inject.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":"1 2","event":"push","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/badid.json"
expect_reject string-id 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/badid.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
expect_reject help-with-junk 2 "help must be the only argument" \
  --queued-json "$TMP/queued.json" --help --bogus
expect_reject malformed-repo 2 "repo must be OWNER/REPO" \
  --queued-json "$TMP/queued.json" --in-progress-json "$TMP/in_progress.json" \
  --repo=../../etc --now "2026-11-23T04:35:00Z"
expect_reject natural-language-now 2 "invalid --now value" \
  --queued-json "$TMP/queued.json" --in-progress-json "$TMP/in_progress.json" \
  --now tomorrow

# #23882: truncated page, status mismatch, duplicate/negative ids,
# run present in both inputs.
printf '%s' '{"total_count":999,"workflow_runs":[{"id":1,"event":"push","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/truncated.json"
expect_reject truncated-queued 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/truncated.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":1,"event":"push","status":"completed","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/status.json"
expect_reject status-mismatch 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/status.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":-1,"event":"push","created_at":"2026-11-11T00:00:00Z"},{"id":-1,"event":"push","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/dupneg.json"
expect_reject duplicate-negative-id 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/dupneg.json" --in-progress-json "$TMP/in_progress.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":7,"event":"push","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/both-q.json"
printf '%s' '{"workflow_runs":[{"id":7,"event":"push","created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/both-p.json"
expect_reject run-in-both-inputs 1 "appears in both" \
  --queued-json "$TMP/both-q.json" --in-progress-json "$TMP/both-p.json" \
  --now "2026-11-23T04:35:00Z"


# #23988: oldest_queued is by instant, not lexical string: a run at
# 12:00+05:00 (07:00Z) is older than one at 08:00Z; equal instants
# tie-break by smallest id regardless of input order.
printf '%s' '{"workflow_runs":[{"id":2,"event":"push","created_at":"2026-11-11T08:00:00Z"},{"id":1,"event":"push","created_at":"2026-11-11T12:00:00+05:00"}]}' >"$TMP/offset-q.json"
printf '%s' '{"workflow_runs":[]}' >"$TMP/empty-p.json"
out="$(bash "$SCRIPT" --queued-json "$TMP/offset-q.json" --in-progress-json "$TMP/empty-p.json" --now "2026-11-23T04:35:00Z")"
echo "$out" | grep -q "ci-queue-snapshot: oldest_queued id=1 created=2026-11-11T12:00:00+05:00"
echo "pass: oldest queued by instant across offsets"
printf '%s' '{"workflow_runs":[{"id":9,"event":"push","created_at":"2026-11-11T08:00:00Z"},{"id":3,"event":"push","created_at":"2026-11-11T13:00:00+05:00"}]}' >"$TMP/tie-q.json"
out="$(bash "$SCRIPT" --queued-json "$TMP/tie-q.json" --in-progress-json "$TMP/empty-p.json" --now "2026-11-23T04:35:00Z")"
echo "$out" | grep -q "ci-queue-snapshot: oldest_queued id=3 created=2026-11-11T13:00:00+05:00"
echo "pass: oldest queued tie breaks by smallest id"

# #23988: present-but-null total_count/status are misshapen, never
# absent; absent keys (above fixtures) stay accepted.
printf '%s' '{"total_count":null,"workflow_runs":[]}' >"$TMP/null-total.json"
expect_reject null-total-count 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/null-total.json" --in-progress-json "$TMP/empty-p.json" \
  --now "2026-11-23T04:35:00Z"
printf '%s' '{"workflow_runs":[{"id":1,"event":"push","status":null,"created_at":"2026-11-11T00:00:00Z"}]}' >"$TMP/null-status.json"
expect_reject null-status 1 "not an object with a workflow_runs array" \
  --queued-json "$TMP/null-status.json" --in-progress-json "$TMP/empty-p.json" \
  --now "2026-11-23T04:35:00Z"

echo 'PASS ci-queue-snapshot fixtures'
