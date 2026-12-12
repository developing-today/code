#!/usr/bin/env bash
# check-fork-schedule-stall.sh — classify a fork's Actions schedule health (#14444).
#
# Distinguishes the two competing diagnoses for a stalled scheduled
# workflow: a single workflow failing (fix the workflow or its
# dispatch path) versus repo-wide cron silence while every other
# event type keeps running (GitHub's scheduled-workflow suppression
# for fork repositories — a platform limit, not a code defect).
#
# Input is a runs JSON document as produced by
# `gh api repos/OWNER/REPO/actions/runs?per_page=N`: either an object
# with a `.workflow_runs` array or a bare array. Each run needs
# `id`, `name`, `event`, `created_at` (conclusion optional).
#
# Output is stable `key=value` lines on stdout: per-workflow last
# schedule event counts, the newest schedule event repo-wide,
# days-since, non-schedule activity after it, and the verdict.
#
# Verdicts:
#   healthy                 newest schedule event within the window
#   repo-wide-cron-silence  schedules older than the window AND at
#                           least one non-schedule run is newer than
#                           the newest schedule event (Actions alive,
#                           crons dead) — escalate as a platform limit
#   single-workflow-or-idle schedules older than the window but no
#                           newer non-schedule activity (repo idle or
#                           one workflow quietly failing — needs a
#                           per-workflow look, not an escalation)
#   no-schedule-data        no schedule events in the input at all
#
# Oracle: the 2026-11-24 developing-today-forks/opencode stall is the
# golden case — last schedule event 2026-11-20T23:01:45Z
# (repo-sweeper success), Dependabot dynamic runs still firing
# 2026-11-24, zero schedule events after 2026-11-20 — verdict
# repo-wide-cron-silence (see the contract test fixtures, which are
# excerpts of that live data with real run IDs).
#
# Usage:
#   check-fork-schedule-stall.sh --runs-json FILE [--now ISO8601] [--min-silent-days N]
#   check-fork-schedule-stall.sh --help
# Exit: 0 = classified (verdict line always present); 2 = usage error; 1 = read/parse error.
set -euo pipefail

usage() {
  sed -n '2,/^set -euo/p' "$0" | sed 's/^# \?//'
}

RUNS_JSON=""
NOW=""
MIN_SILENT_DAYS="2"
SEEN_RUNS_JSON=0
SEEN_NOW=0
SEEN_MIN_SILENT_DAYS=0

usage_error() {
  printf 'check-fork-schedule-stall: %q\n' "$1" >&2
  echo "usage: check-fork-schedule-stall.sh --runs-json FILE [--now ISO8601] [--min-silent-days N]" >&2
  exit 2
}

require_option_value() {
  local option="$1" value="${2-}"
  if [ -z "$value" ] || [[ $value == --* ]]; then
    usage_error "$option needs a value"
  fi
}

# --help is only meaningful as the sole argument.
for arg in "$@"; do
  if { [ "$arg" = "--help" ] || [ "$arg" = "-h" ]; } && [ "$#" -ne 1 ]; then
    usage_error "--help must be the only argument"
  fi
done

while [ "$#" -gt 0 ]; do
  case "$1" in
  --runs-json)
    [ "$SEEN_RUNS_JSON" -eq 0 ] || usage_error "--runs-json may only be specified once"
    require_option_value --runs-json "${2-}"
    SEEN_RUNS_JSON=1
    RUNS_JSON="$2"
    shift 2
    ;;
  --now)
    [ "$SEEN_NOW" -eq 0 ] || usage_error "--now may only be specified once"
    require_option_value --now "${2-}"
    SEEN_NOW=1
    NOW="$2"
    shift 2
    ;;
  --min-silent-days)
    [ "$SEEN_MIN_SILENT_DAYS" -eq 0 ] || usage_error "--min-silent-days may only be specified once"
    require_option_value --min-silent-days "${2-}"
    SEEN_MIN_SILENT_DAYS=1
    MIN_SILENT_DAYS="$2"
    shift 2
    ;;
  --help | -h)
    usage
    exit 0
    ;;
  *)
    usage_error "unexpected argument '$1'"
    ;;
  esac
done

[ -n "$RUNS_JSON" ] || usage_error "--runs-json is required"
[ -f "$RUNS_JSON" ] && [ -r "$RUNS_JSON" ] || {
  printf 'check-fork-schedule-stall: cannot read %q (not a regular file)\n' "$RUNS_JSON" >&2
  exit 1
}
case "$MIN_SILENT_DAYS" in
'' | *[!0-9]*) usage_error "--min-silent-days must be a non-negative integer" ;;
esac
# Bound the width before Python sees it: an unbounded digit string
# trips Python's int-conversion limit as a raw traceback.
[ "${#MIN_SILENT_DAYS}" -le 6 ] ||
  usage_error "--min-silent-days must be at most 999999"

exec python3 - "$RUNS_JSON" "$NOW" "$MIN_SILENT_DAYS" <<'PYEOF'
import json, sys
from datetime import datetime, timezone

path, now_arg, min_days_arg = sys.argv[1], sys.argv[2], int(sys.argv[3])

def parse_ts(s):
    parsed = datetime.fromisoformat(str(s).replace("Z", "+00:00"))
    if parsed.tzinfo is None:
        raise ValueError("timestamp must include a UTC offset")
    return parsed.astimezone(timezone.utc)

try:
    now = parse_ts(now_arg) if now_arg else datetime.now(timezone.utc)
except Exception as exc:
    print(f"check-fork-schedule-stall: invalid --now value: {exc!r}", file=sys.stderr)
    sys.exit(2)

def _no_duplicate_keys(pairs):
    # Duplicate keys last-win in plain json.load, so a run saying
    # "event":"workflow_dispatch","event":"schedule" would certify
    # health the document does not unambiguously state (#23979).
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"duplicate key {key!r} in runs JSON")
        obj[key] = value
    return obj

try:
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh, object_pairs_hook=_no_duplicate_keys)
except Exception as exc:
    print(f"check-fork-schedule-stall: cannot parse {path!r}: {exc!r}", file=sys.stderr)
    sys.exit(1)

runs = doc.get("workflow_runs", doc) if isinstance(doc, dict) else doc
# A total_count larger than the array means a truncated page (#23880):
# classifying it would certify health/silence on partial data.
if isinstance(doc, dict) and "total_count" in doc:
    total = doc["total_count"]
    if not isinstance(total, int) or isinstance(total, bool) or total < 0 \
            or not isinstance(runs, list) or total != len(runs):
        print("check-fork-schedule-stall: total_count does not match the "
              "workflow_runs array (truncated page?)", file=sys.stderr)
        sys.exit(1)
if not isinstance(runs, list):
    print("check-fork-schedule-stall: expected an object with .workflow_runs or a bare array",
          file=sys.stderr)
    sys.exit(1)

def _bad(msg):
    print(f"check-fork-schedule-stall: {msg}", file=sys.stderr)
    sys.exit(1)

def _clean_text(v):
    return isinstance(v, str) and bool(v) and all(ord(c) >= 0x20 and ord(c) != 0x7f for c in v)

seen_ids = set()
for entry in runs:
    if not isinstance(entry, dict):
        _bad("every workflow run must be an object")
    # Each run needs id, name, event, created_at (header contract).
    # Silently dropping a misshapen run would certify no-schedule-data
    # over data that was actually malformed; name/event/conclusion are
    # printed into key=value lines, so control characters there would
    # forge output lines (e.g. a fake verdict=).
    if not isinstance(entry.get("id"), int) or isinstance(entry.get("id"), bool) \
            or entry["id"] <= 0:
        _bad(f"workflow run id must be a positive integer: {entry.get('id')!r}")
    if entry["id"] in seen_ids:
        _bad(f"duplicate workflow run id: {entry['id']!r}")
    seen_ids.add(entry["id"])
    # name is printed into key=value lines: '=' or padding there makes
    # the output ambiguous; event/conclusion are strict tokens, so a
    # padded " schedule" is malformed, not a non-schedule run (#23880).
    if not _clean_text(entry.get("name")) or "=" in entry["name"] \
            or entry["name"] != entry["name"].strip():
        _bad(f"workflow run name must be unpadded text without control characters or '=': {entry.get('name')!r}")
    if not _clean_text(entry.get("event")) \
            or not all(c.isalnum() or c in "_.-" for c in entry["event"]):
        _bad(f"workflow run event must be a strict token: {entry.get('event')!r}")
    if entry.get("conclusion") is not None and (not _clean_text(entry.get("conclusion"))
            or not all(c.isalnum() or c in "_.-" for c in entry["conclusion"])):
        _bad(f"workflow run conclusion must be a strict token: {entry.get('conclusion')!r}")
    if entry.get("created_at") is None:
        _bad("every workflow run needs a created_at timestamp")
    try:
        created = parse_ts(entry["created_at"])
    except Exception as exc:
        _bad(f"invalid created_at {entry['created_at']!r}: {exc}")
    if created > now:
        _bad(f"created_at is in the future: {entry['created_at']!r}")

sched = [r for r in runs if isinstance(r, dict) and r.get("event") == "schedule"
         and r.get("created_at")]
if not sched:
    print("workflows_with_schedule_events=0")
    print("verdict=no-schedule-data")
    sys.exit(0)

by_wf = {}
for r in sched:
    name = str(r.get("name", "?"))
    ts = parse_ts(r["created_at"])
    if name not in by_wf or ts > by_wf[name][0]:
        by_wf[name] = (ts, r.get("id"), r.get("conclusion"))

newest_name = max(by_wf, key=lambda n: by_wf[n][0])
newest_ts, newest_id, newest_conc = by_wf[newest_name]
days_silent = (now - newest_ts).total_seconds() / 86400

fresh_other = 0
for r in runs:
    if not isinstance(r, dict) or r.get("event") == "schedule" or not r.get("created_at"):
        continue
    if parse_ts(r["created_at"]) > newest_ts:
        fresh_other += 1

if days_silent <= min_days_arg:
    verdict = "healthy"
elif fresh_other > 0:
    verdict = "repo-wide-cron-silence"
else:
    verdict = "single-workflow-or-idle"

print(f"workflows_with_schedule_events={len(by_wf)}")
print(f"newest_schedule_event={newest_ts.strftime('%Y-%m-%dT%H:%M:%SZ')}")
print(f"newest_schedule_workflow={newest_name}")
print(f"newest_schedule_run_id={newest_id}")
print(f"newest_schedule_conclusion={newest_conc}")
print(f"days_since_last_schedule={days_silent:.1f}")
print(f"nonschedule_runs_since_last_schedule={fresh_other}")
print(f"verdict={verdict}")
PYEOF
