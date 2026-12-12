#!/usr/bin/env bash
# Post-change queue measurement harness for #2605 (hosted-runner queue
# saturation). Snapshots queued/in_progress workflow runs and prints a
# stable, greppable summary: totals, queued by event, oldest queued run,
# fresh in_progress pickups (created within 2h = runners are live), and
# stale queued runs older than 24h (phantom residue class from the
# 2026-11-11 saturation: zero-job runs the API refuses to cancel).
#
# Contract: ci-queue-snapshot.sh [--queued-json FILE] [--in-progress-json FILE]
#   [--now ISO-8601] [--repo OWNER/REPO]
# No arguments: live fetch via `gh api` for the repo's default remote.
# --queued-json/--in-progress-json: read API-shaped JSON instead of the
#   network (tests, fixtures, archived snapshots). --opt=value works
#   identically to --opt value. Unknown flags, stray positionals, and
#   present-but-valueless options are usage errors (exit 2) naming the
#   offender. No other arguments exist.
# Output: ci-queue-snapshot: <key>=<value> lines on stdout.
set -euo pipefail

QUEUED_JSON=""
INPROGRESS_JSON=""
NOW=""
REPO=""
SEEN_QUEUED_JSON=0
SEEN_INPROGRESS_JSON=0
SEEN_NOW=0
SEEN_REPO=0

duplicate_option() {
  echo "ci-queue-snapshot: $1 may only be specified once" >&2
  usage
  exit 2
}

usage() {
  echo "Usage: ci-queue-snapshot.sh [--queued-json FILE] [--in-progress-json FILE] [--now ISO-8601] [--repo OWNER/REPO]" >&2
}

# --help is only meaningful as the sole argument; combined with
# anything else it must not silently swallow the rest of the line.
for arg in "$@"; do
  if [[ $arg == --help || $arg == -h ]] && [[ $# -ne 1 ]]; then
    echo "ci-queue-snapshot: --help must be the only argument" >&2
    usage
    exit 2
  fi
done

# Strict parse before any subprocess, network, or file write.
while [[ $# -gt 0 ]]; do
  case "$1" in
  --queued-json=*)
    [[ -n ${1#*=} ]] || {
      echo "ci-queue-snapshot: --queued-json requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_QUEUED_JSON -eq 0 ]] || duplicate_option --queued-json
    SEEN_QUEUED_JSON=1
    QUEUED_JSON="${1#*=}"
    shift
    ;;
  --queued-json)
    [[ $# -ge 2 && -n ${2:-} && $2 != --* ]] || {
      echo "ci-queue-snapshot: --queued-json requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_QUEUED_JSON -eq 0 ]] || duplicate_option --queued-json
    SEEN_QUEUED_JSON=1
    QUEUED_JSON="$2"
    shift 2
    ;;
  --in-progress-json=*)
    [[ -n ${1#*=} ]] || {
      echo "ci-queue-snapshot: --in-progress-json requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_INPROGRESS_JSON -eq 0 ]] || duplicate_option --in-progress-json
    SEEN_INPROGRESS_JSON=1
    INPROGRESS_JSON="${1#*=}"
    shift
    ;;
  --in-progress-json)
    [[ $# -ge 2 && -n ${2:-} && $2 != --* ]] || {
      echo "ci-queue-snapshot: --in-progress-json requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_INPROGRESS_JSON -eq 0 ]] || duplicate_option --in-progress-json
    SEEN_INPROGRESS_JSON=1
    INPROGRESS_JSON="$2"
    shift 2
    ;;
  --now=*)
    [[ -n ${1#*=} ]] || {
      echo "ci-queue-snapshot: --now requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_NOW -eq 0 ]] || duplicate_option --now
    SEEN_NOW=1
    NOW="${1#*=}"
    shift
    ;;
  --now)
    [[ $# -ge 2 && -n ${2:-} && $2 != --* ]] || {
      echo "ci-queue-snapshot: --now requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_NOW -eq 0 ]] || duplicate_option --now
    SEEN_NOW=1
    NOW="$2"
    shift 2
    ;;
  --repo=*)
    [[ -n ${1#*=} ]] || {
      echo "ci-queue-snapshot: --repo requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_REPO -eq 0 ]] || duplicate_option --repo
    SEEN_REPO=1
    REPO="${1#*=}"
    shift
    ;;
  --repo)
    [[ $# -ge 2 && -n ${2:-} && $2 != --* ]] || {
      echo "ci-queue-snapshot: --repo requires a value" >&2
      usage
      exit 2
    }
    [[ $SEEN_REPO -eq 0 ]] || duplicate_option --repo
    SEEN_REPO=1
    REPO="$2"
    shift 2
    ;;
  --help | -h)
    usage
    exit 0
    ;;
  --*)
    echo "ci-queue-snapshot: unknown flag $1" >&2
    usage
    exit 2
    ;;
  *)
    echo "ci-queue-snapshot: unexpected positional argument $1" >&2
    usage
    exit 2
    ;;
  esac
done

# Empty --opt= is present-but-valueless: usage error, never the default.
# (Checked inline at each --opt=* arm above via the empty test.)

# A named repo must be exactly OWNER/REPO: it is interpolated into the
# gh api path, so traversal/query shapes are usage errors even when
# both JSON inputs make the live fetch unnecessary.
if [[ -n $REPO && ! $REPO =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9][A-Za-z0-9_.-]*$ ]]; then
  echo "ci-queue-snapshot: --repo must be OWNER/REPO: $REPO" >&2
  usage
  exit 2
fi

# Timestamps must be strict ISO-8601. GNU date -d alone parses natural
# language ("tomorrow", "next week"), which would summarize a
# misshapen snapshot as a healthy queue.
iso8601_epoch() {
  [[ $1 =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(Z|[+-][0-9]{2}:[0-9]{2})$ ]] || return 1
  date -u -d "$1" +%s 2>/dev/null
}

TMP="$(mktemp -d)"
# Guard the mktemp result before use (#23882): an empty result would
# turn every "$TMP/..." path into a root-relative write.
if [[ -z $TMP || ! -d $TMP ]]; then
  echo "ci-queue-snapshot: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$TMP"' EXIT

if [[ -z $NOW ]]; then
  NOW="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
fi
now_epoch="$(iso8601_epoch "$NOW")" || {
  echo "ci-queue-snapshot: invalid --now value: $NOW" >&2
  exit 2
}

if [[ -n $QUEUED_JSON ]]; then
  [[ -f $QUEUED_JSON ]] || {
    echo "ci-queue-snapshot: queued file not found: $QUEUED_JSON" >&2
    exit 1
  }
  cp "$QUEUED_JSON" "$TMP/queued.json"
else
  [[ -n $REPO ]] || REPO="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
  # Merge pages preserving the API total_count so the truncation
  # check below can compare it against the merged array (#23882).
  gh api "repos/$REPO/actions/runs?status=queued&per_page=100" --paginate \
    | jq -s '{total_count: (map(.total_count) | max // 0),
              workflow_runs: (map(.workflow_runs) | add // [])}' >"$TMP/queued.json"
fi

if [[ -n $INPROGRESS_JSON ]]; then
  [[ -f $INPROGRESS_JSON ]] || {
    echo "ci-queue-snapshot: in-progress file not found: $INPROGRESS_JSON" >&2
    exit 1
  }
  cp "$INPROGRESS_JSON" "$TMP/in_progress.json"
else
  [[ -n $REPO ]] || REPO="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
  gh api "repos/$REPO/actions/runs?status=in_progress&per_page=100" --paginate \
    | jq -s '{total_count: (map(.total_count) | max // 0),
              workflow_runs: (map(.workflow_runs) | add // [])}' >"$TMP/in_progress.json"
fi

# Validate both inputs before summarizing: a misshapen document is a
# named input error, never a raw jq/date failure or a vacuous summary.
for snapshot in queued in_progress; do
  expected_status="$snapshot"
  # id/event are printed into the greppable key=value summary, so their
  # shape is part of the contract: a newline in event would forge a
  # summary line and a space in id would shift oldest_queued's fields.
  # total_count must match the array (truncated page, #23882), ids
  # must be positive, exactly representable, and unique, and a run
  # carrying a status must belong to this snapshot kind. An absent
  # total_count/status is the fixture shape; a present-but-null one
  # is misshapen, never absent (#23988).
  if ! jq -e --arg expected "$expected_status" 'type == "object"
      and (.workflow_runs | type == "array")
      and ((has("total_count") | not)
           or ((.total_count | type == "number" and . == floor and . >= 0)
               and (.total_count == (.workflow_runs | length))))
      and (([.workflow_runs[].id] | unique | length) == (.workflow_runs | length))
      and all(.workflow_runs[]; type == "object"
        and (.created_at | type == "string")
        and (.id | type == "number" and . == floor and . > 0
             and . <= 9007199254740991)
        and ((has("status") | not) or (.status == $expected))
        and (.event | type == "string" and test("^[A-Za-z0-9_.-]+$")))' \
      "$TMP/$snapshot.json" >/dev/null 2>&1; then
    echo "ci-queue-snapshot: $snapshot input is not an object with a workflow_runs array of runs with created_at" >&2
    exit 1
  fi
  while IFS= read -r created; do
    created_epoch="$(iso8601_epoch "$created")" || {
      echo "ci-queue-snapshot: invalid created_at in $snapshot input: $created" >&2
      exit 1
    }
    if [[ $created_epoch -gt $now_epoch ]]; then
      echo "ci-queue-snapshot: invalid created_at in $snapshot input (in the future): $created" >&2
      exit 1
    fi
  done < <(jq -r '.workflow_runs[].created_at' "$TMP/$snapshot.json")
done

# A run cannot be both queued and in progress (#23882).
if ! jq -e -n --slurpfile q "$TMP/queued.json" --slurpfile p "$TMP/in_progress.json" \
    '([$q[0].workflow_runs[].id] - [$p[0].workflow_runs[].id] | length)
     == ($q[0].workflow_runs | length)' >/dev/null 2>&1; then
  echo "ci-queue-snapshot: a run id appears in both queued and in-progress inputs" >&2
  exit 1
fi

# Totals come from the run arrays (paginate-safe), not the page's total_count.
queued_total="$(jq -r '.workflow_runs | length' "$TMP/queued.json")"
inprogress_total="$(jq -r '.workflow_runs | length' "$TMP/in_progress.json")"

# Queued by event (stable sort for golden output).
queued_by_event="$(jq -r '.workflow_runs | group_by(.event) | map("\(.[0].event)=\(length)") | sort | join(" ")' "$TMP/queued.json")"
[[ -n $queued_by_event ]] || queued_by_event="(none)"

# Oldest by instant, not by string (#23988): created_at may carry a
# numeric UTC offset, where lexical order is not chronological
# (12:00+05:00 = 07:00Z is older than 08:00Z). Ties break by
# smallest id so the pick never depends on input order.
oldest_line="none"
oldest_epoch=""
oldest_id=""
while IFS=$'\t' read -r run_id created; do
  [[ -n $run_id ]] || continue
  created_epoch="$(iso8601_epoch "$created")" || {
    echo "ci-queue-snapshot: invalid created_at in queued input: $created" >&2
    exit 1
  }
  if [[ -z $oldest_epoch || $created_epoch -lt $oldest_epoch ]] ||
    { [[ $created_epoch -eq $oldest_epoch ]] && [[ $run_id -lt $oldest_id ]]; }; then
    oldest_epoch="$created_epoch"
    oldest_id="$run_id"
    oldest_line="$run_id $created"
  fi
done < <(jq -r '.workflow_runs[] | "\(.id)\t\(.created_at)"' "$TMP/queued.json")

fresh_in_progress=0
while IFS= read -r created; do
  [[ -n $created ]] || continue
  created_epoch="$(date -u -d "$created" +%s)"
  age=$((now_epoch - created_epoch))
  if [[ $age -lt 7200 ]]; then
    fresh_in_progress=$((fresh_in_progress + 1))
  fi
done < <(jq -r '.workflow_runs[].created_at' "$TMP/in_progress.json")

stale_queued=0
while IFS= read -r created; do
  [[ -n $created ]] || continue
  created_epoch="$(date -u -d "$created" +%s)"
  age=$((now_epoch - created_epoch))
  if [[ $age -gt 86400 ]]; then
    stale_queued=$((stale_queued + 1))
  fi
done < <(jq -r '.workflow_runs[].created_at' "$TMP/queued.json")

echo "ci-queue-snapshot: queued_total=$queued_total in_progress_total=$inprogress_total"
echo "ci-queue-snapshot: queued_by_event $queued_by_event"
if [[ $oldest_line == "none" ]]; then
  echo "ci-queue-snapshot: oldest_queued none"
else
  # shellcheck disable=SC2086
  set -- $oldest_line
  echo "ci-queue-snapshot: oldest_queued id=$1 created=$2"
fi
echo "ci-queue-snapshot: fresh_in_progress=$fresh_in_progress"
echo "ci-queue-snapshot: stale_queued_older_than_24h=$stale_queued"
