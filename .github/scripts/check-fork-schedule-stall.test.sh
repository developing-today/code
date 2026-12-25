#!/usr/bin/env bash
# check-fork-schedule-stall.test.sh — contract tests for the fork
# schedule-stall classifier (#14444). Builds fixture runs documents
# and asserts the verdict line plus the measured fields.
#
# Oracle: the stall fixture is an excerpt of live
# developing-today-forks/opencode data from 2026-11-24 (real run
# IDs): last schedule event repo-sweeper 44833661765 at
# 2026-11-20T23:01:45Z, agents 44826053161 failed at 22:06Z on the
# pm-dispatch 502, Dependabot dynamic runs still firing 11-24.
# Verdict must be repo-wide-cron-silence. The healthy and idle
# fixtures are synthetic companions pinning the other branches.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-fork-schedule-stall.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fail_count=0

# expect_verdict FIXTURE NOW WANT_VERDICT [WANT_PATTERN...]
expect_verdict() {
  local fixture="$1" now="$2" want="$3"
  shift 3
  local out rc
  out="$(bash "$CHECK" --runs-json "$fixture" --now "$now" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "FAIL $want: exit $rc"
    echo "$out" | head -5
    fail_count=$((fail_count + 1))
    return
  fi
  local got
  got="$(grep -E '^verdict=' <<<"$out" || true)"
  if [ "$got" != "verdict=$want" ]; then
    echo "FAIL $want: got '$got'"
    echo "$out" | head -8
    fail_count=$((fail_count + 1))
    return
  fi
  local pat ok=1
  for pat in "$@"; do
    if ! grep -qF "$pat" <<<"$out"; then
      echo "FAIL $want: output missing '$pat'"
      echo "$out" | head -8
      ok=0
      fail_count=$((fail_count + 1))
    fi
  done
  [ "$ok" -eq 1 ] && echo "pass $want"
}

# Fixture 1: the live 2026-11-24 stall (real run IDs, trimmed fields).
cat >"$TMP/stall.json" <<'JSON'
{"workflow_runs": [
  {"id": 45459750765, "name": "npm_and_yarn", "event": "dynamic", "conclusion": null, "created_at": "2026-11-24T18:27:30Z"},
  {"id": 44833661765, "name": "repo-sweeper", "event": "schedule", "conclusion": "success", "created_at": "2026-11-20T23:01:45Z"},
  {"id": 44832026321, "name": "auto-format", "event": "schedule", "conclusion": "success", "created_at": "2026-11-20T22:49:09Z"},
  {"id": 44826053161, "name": "agents", "event": "schedule", "conclusion": "failure", "created_at": "2026-11-20T22:06:00Z"},
  {"id": 44803563625, "name": "models-snapshot", "event": "schedule", "conclusion": "success", "created_at": "2026-11-20T19:35:29Z"}
]}
JSON

# Fixture 2: healthy — a schedule event 3 hours ago.
cat >"$TMP/healthy.json" <<'JSON'
{"workflow_runs": [
  {"id": 999, "name": "agents", "event": "schedule", "conclusion": "success", "created_at": "2026-11-24T18:00:00Z"},
  {"id": 998, "name": "repo-sweeper", "event": "schedule", "conclusion": "success", "created_at": "2026-11-23T23:00:00Z"}
]}
JSON

# Fixture 3: idle — old schedules, nothing newer of any kind.
cat >"$TMP/idle.json" <<'JSON'
{"workflow_runs": [
  {"id": 997, "name": "agents", "event": "schedule", "conclusion": "failure", "created_at": "2026-11-20T22:06:00Z"},
  {"id": 996, "name": "repo-sweeper", "event": "schedule", "conclusion": "success", "created_at": "2026-11-20T23:01:45Z"}
]}
JSON

NOW="2026-11-24T21:00:00Z"

expect_verdict "$TMP/stall.json" "$NOW" "repo-wide-cron-silence" \
  "workflows_with_schedule_events=4" \
  "newest_schedule_event=2026-11-20T23:01:45Z" \
  "newest_schedule_workflow=repo-sweeper" \
  "days_since_last_schedule=3.9" \
  "nonschedule_runs_since_last_schedule=1"

expect_verdict "$TMP/healthy.json" "$NOW" "healthy" \
  "newest_schedule_workflow=agents"

expect_verdict "$TMP/idle.json" "$NOW" "single-workflow-or-idle" \
  "nonschedule_runs_since_last_schedule=0"

# Bare-array input shape is accepted.
python3 - "$TMP/stall.json" "$TMP/bare.json" <<'PYEOF'
import json, sys
runs = json.load(open(sys.argv[1]))["workflow_runs"]
json.dump(runs, open(sys.argv[2], "w"))
PYEOF
expect_verdict "$TMP/bare.json" "$NOW" "repo-wide-cron-silence"

# Strict contract: usage errors have exit 2, and a present-but-empty
# option or a following flag cannot silently become a value/default.
expect_exit() {
  local name="$1" want_rc="$2"
  shift 2
  local rc
  if bash "$CHECK" "$@" >"$TMP/$name.out" 2>&1; then
    rc=0
  else
    rc=$?
  fi
  if [ "$rc" -ne "$want_rc" ]; then
    echo "FAIL $name: expected exit $want_rc, got $rc"
    cat "$TMP/$name.out"
    fail_count=$((fail_count + 1))
  else
    echo "pass $name"
  fi
}

expect_exit usage-unknown-flag 2 --bogus-flag
expect_exit usage-missing-argument 2
expect_exit usage-missing-runs-json-value 2 --runs-json
expect_exit usage-next-option-is-not-value 2 --runs-json --now "$NOW"
expect_exit usage-empty-now 2 --runs-json "$TMP/stall.json" --now ""
expect_exit usage-invalid-now 2 --runs-json "$TMP/stall.json" --now not-a-timestamp
expect_exit usage-duplicate-option 2 --runs-json "$TMP/stall.json" --runs-json "$TMP/idle.json"
expect_exit input-missing-file 1 --runs-json "$TMP/missing.json"

# Misshapen input is a named parse error, never a traceback or a hang:
# a FIFO is refused before opening, malformed/naive/numeric created_at
# and non-object run entries are rejected with exit 1.
mkfifo "$TMP/runs.fifo"
expect_exit input-fifo 1 --runs-json "$TMP/runs.fifo"
printf '%s' '{"workflow_runs":[{"event":"schedule","created_at":"not-a-date","name":"x"}]}' >"$TMP/bad-ts.json"
expect_exit input-malformed-created-at 1 --runs-json "$TMP/bad-ts.json"
printf '%s' '{"workflow_runs":[{"event":"schedule","created_at":"2026-01-01T00:00:00","name":"x"}]}' >"$TMP/naive-ts.json"
expect_exit input-naive-created-at 1 --runs-json "$TMP/naive-ts.json"
printf '%s' '{"workflow_runs":[{"event":"schedule","created_at":12345,"name":"x"}]}' >"$TMP/numeric-ts.json"
expect_exit input-numeric-created-at 1 --runs-json "$TMP/numeric-ts.json"
printf '%s' '{"workflow_runs":["not-a-run"]}' >"$TMP/non-object.json"
expect_exit input-non-object-run 1 --runs-json "$TMP/non-object.json"
for name in input-fifo input-malformed-created-at input-naive-created-at \
  input-numeric-created-at input-non-object-run; do
  if grep -q "Traceback" "$TMP/$name.out"; then
    echo "FAIL $name: leaked a Python traceback"
    cat "$TMP/$name.out"
    fail_count=$((fail_count + 1))
  fi
done

# Boundary hardening: forged verdict lines, future schedules,
# misshapen runs silently dropped, --help with junk, unbounded days.
printf '%s' '[{"id":1,"name":"wf\nverdict=healthy","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]' >"$TMP/inject.json"
expect_exit input-name-injection 1 --runs-json "$TMP/inject.json" --now "$NOW"
printf '%s' '[{"id":1,"name":"wf","event":"schedule","created_at":"2027-01-01T00:00:00Z"}]' >"$TMP/future.json"
expect_exit input-future-schedule 1 --runs-json "$TMP/future.json" --now "$NOW"
printf '%s' '[{"event":"schedule"}]' >"$TMP/misshapen.json"
expect_exit input-misshapen-run 1 --runs-json "$TMP/misshapen.json" --now "$NOW"
printf '%s' '[{"id":"1","name":"wf","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]' >"$TMP/strid.json"
expect_exit input-string-id 1 --runs-json "$TMP/strid.json" --now "$NOW"
expect_exit usage-help-with-junk 2 --help --bogus
expect_exit usage-unbounded-days 2 --runs-json "$TMP/stall.json" \
  --min-silent-days 99999999999999999999999999999999999999999999999999
for name in input-name-injection input-future-schedule input-misshapen-run \
  input-string-id usage-unbounded-days; do
  if grep -q "Traceback" "$TMP/$name.out"; then
    echo "FAIL $name: leaked a Python traceback"
    fail_count=$((fail_count + 1))
  fi
done

# #23880: truncated page, duplicate/negative ids, '=' in name, padded event.
printf '%s' '{"total_count":500,"workflow_runs":[{"id":1,"name":"wf","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]}' >"$TMP/truncated.json"
expect_exit input-truncated-page 1 --runs-json "$TMP/truncated.json" --now "$NOW"
printf '%s' '[{"id":1,"name":"wf","event":"schedule","created_at":"2026-11-20T00:00:00Z"},{"id":1,"name":"wf","event":"push","created_at":"2026-11-21T00:00:00Z"}]' >"$TMP/dupid.json"
expect_exit input-duplicate-id 1 --runs-json "$TMP/dupid.json" --now "$NOW"
printf '%s' '[{"id":-5,"name":"wf","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]' >"$TMP/negid.json"
expect_exit input-negative-id 1 --runs-json "$TMP/negid.json" --now "$NOW"
printf '%s' '[{"id":1,"name":"evil=verdict","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]' >"$TMP/eqname.json"
expect_exit input-equals-name 1 --runs-json "$TMP/eqname.json" --now "$NOW"
printf '%s' '[{"id":1,"name":"wf","event":" schedule","created_at":"2026-11-20T00:00:00Z"}]' >"$TMP/paddedevent.json"
expect_exit input-padded-event 1 --runs-json "$TMP/paddedevent.json" --now "$NOW"

# #23979: duplicate JSON keys must not last-win into a healthy verdict.
printf '%s' '[{"id":1,"name":"wf","event":"workflow_dispatch","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]' >"$TMP/dupevent.json"
expect_exit input-duplicate-event-key 1 --runs-json "$TMP/dupevent.json" --now "$NOW"
printf '%s' '{"workflow_runs":[],"workflow_runs":[{"id":1,"name":"wf","event":"schedule","created_at":"2026-11-20T00:00:00Z"}]}' >"$TMP/duptop.json"
expect_exit input-duplicate-top-key 1 --runs-json "$TMP/duptop.json" --now "$NOW"

# Newline-forging (#24237): newline-bearing arguments and runs paths
# must be quoted (%q / !r), never echoed raw where they would forge
# an ::error:: workflow-command line.
expect_exit usage-newline-argument 2 $'x\n::error::FORGED'
expect_exit input-newline-runs-json 1 --runs-json $'x\n::error::FORGED'
printf 'not json' >"$TMP/"$'runs\n::error::FORGED.json'
expect_exit input-newline-runs-file 1 --runs-json "$TMP/"$'runs\n::error::FORGED.json'
for name in usage-newline-argument input-newline-runs-json input-newline-runs-file; do
  if grep -qx '::error::FORGED' "$TMP/$name.out"; then
    echo "FAIL $name: forged a log line"
    cat "$TMP/$name.out"
    fail_count=$((fail_count + 1))
  fi
done

if [ "$fail_count" -ne 0 ]; then
  echo "$fail_count failure(s)" >&2
  exit 1
fi
echo "check-fork-schedule-stall: all contract tests pass"
