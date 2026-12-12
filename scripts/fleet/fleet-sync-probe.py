#!/usr/bin/env python3
"""fleet-sync-probe.py — judge one fork's sync-upstream freshness (#12235).

Reads the sync-upstream workflow runs for one fleet fork (as returned by
``gh api repos/<owner>/<repo>/actions/workflows/sync-upstream.yml/runs``,
either the ``{"workflow_runs": [...]}`` object or a bare list) and decides
whether that fork's upstream sync is healthy.

Verdict FAIL (exit 1) when either half of #12235 step 4's "visible within
a day" holds:

- the latest run overall failed (conclusion failure/cancelled/timed_out)
  — the fork's sync is currently broken, e.g. a merge conflict like the
  2026-11-21 org-fork failure (run 44900082037); or
- there is no successful *scheduled* run within --max-age-hours — the
  schedule never fired or was dropped, the silent gap 2026-11-06..21 in
  both forks. Dispatch successes do not satisfy this half: a manual
  dispatch proves the fork is level, not that its schedule works.

Verdict PASS (exit 0) otherwise. A run still in progress (conclusion
null) is neither a failure nor a success.

Oracle: the GitHub Actions runs API for the fork (event, conclusion,
created_at of each run, newest first) plus the wall clock. The contract
tests in .github/scripts/fleet-sync-probe.test.sh feed canned runs
shapes, including the real 2026-11-22 shapes of both forks.

Argument contract (#3352): the whole command line is declared below
and parsed strictly by argparse — an unknown flag, a stray positional,
or a missing required option is a usage error (exit 2). --opt=value and
--opt value are equivalent; a present-but-valueless option is a usage
error. A --now value pins the clock for tests; without it the script
uses the current UTC time.

Exit codes: 0 pass, 1 fail (or unreadable/invalid runs input, named on
stderr), 2 usage error.
"""

import argparse
import json
import math
import os
import re
import stat
import sys
from datetime import datetime, timedelta, timezone

FAILURE_CONCLUSIONS = {
    "failure",
    "cancelled",
    "timed_out",
    "startup_failure",
    "action_required",
    "stale",
}
KNOWN_CONCLUSIONS = FAILURE_CONCLUSIONS | {"success", "neutral", "skipped"}
REPO_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9][A-Za-z0-9_.-]*$")
MAX_RUNS_BYTES = 16 * 1024 * 1024
FUTURE_SKEW = timedelta(minutes=5)


def parse_time(value, what):
    """Parse an ISO 8601 timestamp (trailing Z allowed) to an aware datetime."""
    parsed = None
    if isinstance(value, str) and value == value.strip() and "T" in value:
        try:
            parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
        except ValueError:
            parsed = None
    if parsed is None or parsed.tzinfo is None:
        print(
            f"fleet-sync-probe: {what} {value!r} is not an offset-aware "
            "ISO 8601 timestamp",
            file=sys.stderr,
        )
        sys.exit(1)
    return parsed


def load_runs(path):
    try:
        info = os.stat(path)
    except OSError as exc:
        print(f"fleet-sync-probe: cannot read runs file: {exc}", file=sys.stderr)
        sys.exit(1)
    if not stat.S_ISREG(info.st_mode):
        print(
            "fleet-sync-probe: cannot read runs file: not a regular file",
            file=sys.stderr,
        )
        sys.exit(1)
    if info.st_size > MAX_RUNS_BYTES:
        print("fleet-sync-probe: runs file is implausibly large", file=sys.stderr)
        sys.exit(1)
    try:
        with open(path, encoding="utf-8") as fh:
            doc = json.load(fh)
    except OSError as exc:
        print(f"fleet-sync-probe: cannot read runs file: {exc}", file=sys.stderr)
        sys.exit(1)
    except (json.JSONDecodeError, UnicodeDecodeError) as exc:
        print(f"fleet-sync-probe: invalid JSON in runs file: {exc}", file=sys.stderr)
        sys.exit(1)
    if isinstance(doc, dict):
        runs = doc.get("workflow_runs")
        total = doc.get("total_count")
        if total is not None and (
            isinstance(total, bool)
            or not isinstance(total, int)
            or not isinstance(runs, list)
            or total < len(runs)
        ):
            print(
                "fleet-sync-probe: total_count is inconsistent with the "
                "workflow_runs list",
                file=sys.stderr,
            )
            sys.exit(1)
    else:
        runs = doc
    if not isinstance(runs, list):
        print(
            "fleet-sync-probe: runs file must hold a workflow_runs list "
            "or a bare list of runs",
            file=sys.stderr,
        )
        sys.exit(1)
    seen_ids = set()
    previous_created = None
    for run in runs:
        if not isinstance(run, dict):
            print("fleet-sync-probe: every run must be an object", file=sys.stderr)
            sys.exit(1)
        run_id = run.get("id")
        if isinstance(run_id, bool) or not isinstance(run_id, int) or run_id <= 0:
            print(
                "fleet-sync-probe: every run needs a positive integer id",
                file=sys.stderr,
            )
            sys.exit(1)
        if run_id in seen_ids:
            print(f"fleet-sync-probe: duplicate run id {run_id}", file=sys.stderr)
            sys.exit(1)
        seen_ids.add(run_id)
        event = run.get("event")
        if (
            not isinstance(event, str)
            or not event
            or event != event.strip()
            or any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in event)
        ):
            print(
                "fleet-sync-probe: every run needs a clean event name", file=sys.stderr
            )
            sys.exit(1)
        conclusion = run.get("conclusion")
        if conclusion is not None and conclusion not in KNOWN_CONCLUSIONS:
            print(
                f"fleet-sync-probe: unknown run conclusion {conclusion!r}",
                file=sys.stderr,
            )
            sys.exit(1)
        created = parse_time(run.get("created_at"), "created_at")
        if previous_created is not None and created > previous_created:
            print(
                "fleet-sync-probe: runs are not newest-first; refusing to "
                "guess which run is latest",
                file=sys.stderr,
            )
            sys.exit(1)
        previous_created = created
    return runs


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Judge one fleet fork's sync-upstream freshness (#12235).",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--repo",
        required=True,
        action="append",
        help="fork under test, e.g. developing-today/fleet",
    )
    parser.add_argument(
        "--runs-json",
        required=True,
        action="append",
        help="path to a runs-API JSON file (workflow_runs "
        "object or bare list, newest first)",
    )
    parser.add_argument(
        "--max-age-hours",
        type=float,
        action="append",
        default=None,
        help="a scheduled success older than this is stale "
        "(default 30: sync cron 04:23 UTC plus the "
        "~8h load delay observed 2026-11-05..22)",
    )
    parser.add_argument(
        "--now",
        action="append",
        default=None,
        help="ISO 8601 clock override (tests); default: now UTC",
    )
    argv = list(sys.argv[1:] if argv is None else argv)
    if any(arg in ("-h", "--help") for arg in argv) and len(argv) != 1:
        parser.error("--help must be the only argument")
    args = parser.parse_args(argv)
    for name in ("repo", "runs_json", "max_age_hours", "now"):
        values = getattr(args, name)
        if values is not None and len(values) != 1:
            parser.error(f"--{name.replace('_', '-')} must appear exactly once")
    args.repo = args.repo[0]
    args.runs_json = args.runs_json[0]
    args.max_age_hours = 30.0 if args.max_age_hours is None else args.max_age_hours[0]
    args.now = None if args.now is None else args.now[0]
    if not REPO_RE.fullmatch(args.repo) or ".." in args.repo:
        parser.error("--repo must be an owner/name pair with no padding")
    if (
        not args.runs_json
        or args.runs_json != args.runs_json.strip()
        or any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in args.runs_json)
    ):
        parser.error("--runs-json must be a non-empty unpadded path")
    if (
        not math.isfinite(args.max_age_hours)
        or args.max_age_hours <= 0
        or args.max_age_hours > 24 * 366
    ):
        parser.error("--max-age-hours must be finite, positive, and at most a year")

    if args.now is not None and not args.now.strip():
        parser.error("--now must not be empty")
    now = (
        parse_time(args.now, "--now")
        if args.now is not None
        else datetime.now(timezone.utc)
    )
    runs = load_runs(args.runs_json)

    if not runs:
        print(f"repo={args.repo} verdict=fail detail=no sync-upstream runs at all")
        return 1

    if parse_time(runs[0].get("created_at"), "created_at") > now + FUTURE_SKEW:
        print(
            f"repo={args.repo} verdict=fail detail=latest sync run is "
            f"dated in the future: {runs[0].get('created_at')}"
        )
        return 1

    latest = runs[0]
    latest_id = latest.get("id", "?")
    latest_event = latest.get("event", "?")
    latest_conclusion = latest.get("conclusion")
    latest_created = latest.get("created_at", "?")

    schedule_successes = [
        r
        for r in runs
        if r.get("event") == "schedule" and r.get("conclusion") == "success"
    ]
    if schedule_successes:
        last_ok = parse_time(schedule_successes[0].get("created_at", ""), "created_at")
        age_hours = (now - last_ok).total_seconds() / 3600.0
        schedule_detail = (
            f"last scheduled success "
            f"{schedule_successes[0].get('created_at')} "
            f"({age_hours:.1f}h ago)"
        )
    else:
        age_hours = None
        schedule_detail = "no successful scheduled sync ever"

    if latest_conclusion in FAILURE_CONCLUSIONS:
        print(
            f"repo={args.repo} verdict=fail "
            f"detail=latest sync failed: run {latest_id} "
            f"({latest_event}, {latest_conclusion}, {latest_created}); "
            f"{schedule_detail}"
        )
        return 1
    if age_hours is None or age_hours > args.max_age_hours:
        print(
            f"repo={args.repo} verdict=fail "
            f"detail=no successful scheduled sync within "
            f"{args.max_age_hours:g}h: {schedule_detail}; latest run "
            f"{latest_id} ({latest_event}, "
            f"{latest_conclusion or latest.get('status', '?')}, "
            f"{latest_created})"
        )
        return 1

    print(
        f"repo={args.repo} verdict=pass "
        f"detail={schedule_detail}; latest run {latest_id} "
        f"({latest_event}, {latest_conclusion or latest.get('status', '?')}, "
        f"{latest_created})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
