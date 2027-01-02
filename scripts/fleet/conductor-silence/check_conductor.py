#!/usr/bin/env python3
"""Conductor-silence heartbeat for the fleet conductor (code#15123).

The gap this closes: the fleet conductor (babysitter/dispatcher
successor since the 2026-10-30 cutover, code#2153) owns stall
detection / nudges / session recovery for non-lane sessions, but
nothing watched the conductor itself. Its cycle series simply stopped
being launched after the 2026-11-24T04:25Z cycle, and the silence was
only noticed by a meta-review ~33h later (code#15123). The existing
fleet-watchdog checks Muse cron jobs; the conductor was a laptop
OpenCode session series with no schedule definition on any surface,
so no job-based watchdog could see it stop.

This probe asserts on the one surface that cannot lie that way: the
conductor's own cycle record. Since the hosted cutover (code#16851)
that record is the hosted conductor door's cycle list — every driver,
hosted or fallback, records its completed cycles in the same D1
`conductor_cycles` rows behind `GET /cycles`, so the door is the one
series every conductor writes to. The probe reads the newest cycle
timestamp there and measures its age. Past the threshold (default
2h — the bound set by code#15123; at the hosted driver's 15-minute
cadence that is eight missed ticks) the conductor is _silent_ and
gets exactly one tracking issue, filed in developing-today/code and
updated — never duplicated — on subsequent silent passes.

The probe never consults scheduler state (cron lists, OpenChamber
scheduledTasks, systemd timers) as evidence of health: the verified
cause of the 2026-11-24 silence is that no schedule existed at all,
so scheduler state is exactly the surface that read "nothing wrong".
Its only reads are the conductor's cycle record (the door, or the
legacy laptop log with --log-file) and the tracking-issue search;
its only writes are the tracking issue (create once, comment
thereafter).

Default is observe-only (dry-run): the probe prints the actions it
would take and writes nothing. Pass `--apply` to file/update.

Usage:
    check_conductor.py [--apply] [--threshold-hours H]
                       [--door-url URL] [--token-file PATH]
                       [--log-file PATH] [--now ISO8601]
                       [--fixture JSON]

Source precedence: `--fixture` (offline tests) replaces every read;
`--log-file` reads the legacy laptop conductor log; otherwise the
hosted door is read — `--door-url` or $CONDUCTOR_URL or the default
door URL, with the caller token from $FLEET_CONDUCTOR_TOKEN or the
0600 token file (default ~/.config/fleet/conductor-door-token; the
token's plaintext lives in Bitwarden Secrets by the name
fleet.conductor-hosted-token). The fixture is shaped
{"cycles": [<ISO8601>, ...], "tracking": <issue number or null>},
or {"door_cycles": [<GET /cycles row>, ...], "tracking": ...} to
exercise the door-row parsing offline. The printed document also
carries `dispatch_evidence` (code#16840), a read-only summary of the
bounded door window's completed cycles and newest measured dispatch
count; it never changes the silence verdict or exit code, and it is
`unavailable` for legacy/log/error reads and for unverified identity.
"""

from __future__ import annotations

import argparse
import http.client
import json
import math
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

TRACKING_REPO = "developing-today/code"

DEFAULT_THRESHOLD_HOURS = 2.0

# The hosted conductor door (code#16851): the same base URL and token
# resolution as the seat client, pkgs/fleet/conductor-hosted/client.
DEFAULT_DOOR_URL = "https://fleet-conductor-hosted.developing-today.workers.dev"
DEFAULT_TOKEN_FILE = "~/.config/fleet/conductor-door-token"
# The verdict needs the newest completed cycle only (stood-down
# ticks write no rows, so the newest row is the newest cycle). The
# page stays small on purpose: a few rows of history cover a
# malformed newest row, and a small body is the robust read through
# a flaky proxy (a 50-row page truncated mid-body live, 2026-12-01).
DOOR_CYCLES_LIMIT = 5
# The door sits behind Cloudflare's bot layer, which 403s the default
# Python-urllib user agent before the Worker's own auth runs (verified
# live 2026-12-01: urllib UA 403, this UA 200, same token). An API
# client identifies itself; that is what this header is.
DOOR_USER_AGENT = "conductor-silence/1.0"

# Every external call is bounded (code#11468): a hung gh or door would
# otherwise hang the watchdog itself, which is the one outcome a
# silence probe cannot afford. A timeout is a probe error, never a
# verdict.
GH_TIMEOUT_S = 60.0
DOOR_TIMEOUT_S = 60.0

TRACKING_TITLE_PREFIX = "Conductor silence: "
TRACKING_LABELS = ["kind/bug", "source/ci-watch", "priority/high"]

# A cycle entry in conductor-log.md carries its cycle timestamp in
# ISO8601 UTC form (the last pre-silence entry is the
# 2026-11-24T04:25Z cycle, per code#15123's evidence).
CYCLE_TS_RE = re.compile(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2})?(?:Z|\+00:00)")


def parse_ts(value: str) -> datetime:
    dt = datetime.fromisoformat(value.replace("Z", "+00:00"))
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt


def cycle_timestamps(log_text: str) -> list[datetime]:
    """Every cycle timestamp in the log, in file order."""
    return [parse_ts(m.group(0)) for m in CYCLE_TS_RE.finditer(log_text)]


def cycles_from_door_rows(rows: object) -> list[datetime]:
    """Cycle timestamps from GET /cycles rows, newest first as served.

    A row's completion time is `finished_at`; a row recorded without
    one counts at its `started_at`. Rows with neither (or with
    unparseable values) are skipped: one malformed row must not mask
    the series, and must not fabricate a cycle either.
    """
    if not isinstance(rows, list):
        raise ValueError("door response 'cycles' is not a list")
    cycles: list[datetime] = []
    for row in rows:
        if not isinstance(row, dict):
            continue
        raw = row.get("finished_at") or row.get("started_at")
        if not isinstance(raw, str):
            continue
        try:
            cycles.append(parse_ts(raw))
        except ValueError:
            continue
    return cycles


def last_cycle(cycles: list[datetime], now: datetime) -> datetime | None:
    """The newest cycle at or before `now`.

    Future timestamps are ignored: a clock-skewed or pre-dated entry
    must not mask a silence that has already happened.
    """
    past = [c for c in cycles if c <= now]
    return max(past) if past else None


def evaluate(cycles: list[datetime], now: datetime, threshold_hours: float) -> dict:
    """The conductor's silence verdict from its cycle record only."""
    last = last_cycle(cycles, now)
    if last is None:
        return {
            "status": "silent",
            "age_hours": None,
            "threshold_hours": threshold_hours,
            "last_cycle": None,
            "reason": "no cycle timestamp at or before now in the conductor cycle record",
        }
    age_hours = (now - last).total_seconds() / 3600.0
    return {
        "status": "silent" if age_hours > threshold_hours else "ok",
        "age_hours": round(age_hours, 3),
        "threshold_hours": threshold_hours,
        "last_cycle": last.isoformat(),
        "reason": None,
    }


IDENTITY_UNAVAILABLE_REASON = (
    "the conductor cycle API carries no verified enrolled-identity evidence; "
    "driver labels and notes are not identity proof"
)


def is_nonnegative_int(value: object) -> bool:
    """An exact count: a nonnegative int, never a bool (bool is an int in Python)."""
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def count_or_none(value: object) -> int | None:
    return value if is_nonnegative_int(value) else None


def completed_cycle_entries(rows: list, now: datetime) -> list[tuple[datetime, dict]]:
    """(completion, row) for rows completed at or before `now`.

    Only a parseable `finished_at` counts: an incomplete row (no
    finished_at) and a future, non-string or unparseable completion are
    not evidence of a completed cycle. Non-object rows are skipped.
    """
    entries: list[tuple[datetime, dict]] = []
    for row in rows[:DOOR_CYCLES_LIMIT]:
        if not isinstance(row, dict):
            continue
        raw = row.get("finished_at")
        if not isinstance(raw, str):
            continue
        try:
            finished = parse_ts(raw)
        except ValueError:
            continue
        if finished <= now:
            entries.append((finished, row))
    return entries


def cycle_summary(row: dict) -> dict:
    return {
        "cycle_id": row.get("cycle_id"),
        "driver": row.get("driver"),
        "finished_at": row.get("finished_at"),
        "swept": count_or_none(row.get("swept")),
        "dispatched": count_or_none(row.get("dispatched")),
        "nudged": count_or_none(row.get("nudged")),
    }


def dispatch_evidence(rows: list, now: datetime) -> dict:
    """Read-only dispatch evidence from the bounded door window (code#16840).

    This is not a health verdict: the heartbeat's evaluation stays
    independent. The window is the first DOOR_CYCLES_LIMIT rows of the
    same door read, so `window.rows` and the absence of an older row
    say nothing about history outside it. `latest_cycle` is the newest
    completed row (which may carry a null count); `newest_measured` is
    the newest completed row whose `dispatched` is an exact nonnegative
    integer, so a measured cycle survives a newer hosted null row.
    Identity is always unavailable: driver and notes never prove it.
    """
    entries = completed_cycle_entries(rows, now)
    latest = max(entries, key=lambda entry: entry[0])[1] if entries else None
    measured = [
        entry for entry in entries if is_nonnegative_int(entry[1].get("dispatched"))
    ]
    newest_measured = max(measured, key=lambda entry: entry[0])[1] if measured else None
    return {
        "status": "measured" if newest_measured is not None else "unobserved",
        "reason": None,
        "window": {
            "limit": DOOR_CYCLES_LIMIT,
            "rows": len(rows[:DOOR_CYCLES_LIMIT]) if isinstance(rows, list) else 0,
        },
        "latest_cycle": cycle_summary(latest) if latest is not None else None,
        "newest_measured": (
            cycle_summary(newest_measured) if newest_measured is not None else None
        ),
        "identity": {
            "status": "unavailable",
            "reason": IDENTITY_UNAVAILABLE_REASON,
        },
    }


def unavailable_dispatch_evidence(reason: str) -> dict:
    """Input that cannot supply dispatch evidence — never "unobserved"."""
    return {
        "status": "unavailable",
        "reason": reason,
        "window": None,
        "latest_cycle": None,
        "newest_measured": None,
        "identity": {
            "status": "unavailable",
            "reason": IDENTITY_UNAVAILABLE_REASON,
        },
    }


def tracking_title() -> str:
    return (
        f"{TRACKING_TITLE_PREFIX}fleet-conductor — no completed cycle within threshold"
    )


def plan_actions(evaluation: dict, tracking: int | None) -> list[dict]:
    """File-or-update plan: exactly one tracking issue per silence."""
    if evaluation["status"] != "silent":
        return [{"action": "none", "issue": None}]
    if tracking:
        return [{"action": "update", "issue": tracking}]
    return [{"action": "file", "issue": None}]


def tracking_body(ev: dict) -> str:
    if ev["last_cycle"] is None:
        last_line = "Last completed cycle seen: none in the conductor cycle record."
    else:
        last_line = (
            f"Last completed cycle seen: {ev['last_cycle']} "
            f"({ev['age_hours']}h ago at filing)."
        )
    return (
        "The conductor-silence heartbeat (scripts/fleet/conductor-silence, "
        "code#15123) found no completed fleet-conductor cycle within its "
        f"{ev['threshold_hours']}h threshold.\n\n{last_line}\n\n"
        "Silence is the conductor's failure mode: the 2026-11-24 stop "
        "created no failures to file on — the cycle series simply stopped "
        "being launched — and stayed invisible for ~33h until a "
        "meta-review noticed. This probe asserts on the conductor's own "
        "cycle record only — the hosted conductor door's cycle list "
        "(GET /cycles, code#16851), where every driver records its "
        "completed cycles; scheduler state is never consulted, because "
        "the absence of any schedule was the cause. The conductor owns "
        "stall detection / nudges / session recovery for non-lane "
        "sessions, so while it is silent a real stall in such a session "
        "has no owner.\n\n"
        "Filed by conductor-silence heartbeat (fleet). One tracking issue "
        "per silence; subsequent silent passes update this issue instead "
        "of filing duplicates. Close it when cycles resume; a later "
        "silence files a fresh issue."
    )


# --- GitHub access (gh CLI only; tracking-issue search is the only read) ---


def gh(args: list[str]) -> str:
    """Run one gh command, bounded by GH_TIMEOUT_S, and return stdout.

    Raises CalledProcessError, TimeoutExpired or OSError; callers turn
    those into an error record (see PROBE_ERRORS)."""
    return subprocess.run(
        ["gh"] + args,
        capture_output=True,
        text=True,
        check=True,
        timeout=GH_TIMEOUT_S,
    ).stdout


def gh_json(args: list[str]) -> list | dict:
    out = gh(args)
    return json.loads(out) if out.strip() else []


# What the GitHub read or write can raise. Each is recorded and the
# pass reports it instead of producing a verdict from partial data
# (code#11468).
PROBE_ERRORS = (
    subprocess.CalledProcessError,
    subprocess.TimeoutExpired,
    OSError,
    json.JSONDecodeError,
)


def describe_error(err: BaseException) -> str:
    if isinstance(err, subprocess.TimeoutExpired):
        return f"gh timed out after {err.timeout:g}s: {' '.join(err.cmd[:3])}"
    if isinstance(err, subprocess.CalledProcessError):
        detail = (err.stderr or "").strip().splitlines()
        tail = f": {detail[-1]}" if detail else ""
        return f"gh exited {err.returncode}: {' '.join(err.cmd[:3])}{tail}"
    if isinstance(err, json.JSONDecodeError):
        return f"gh returned unparseable JSON: {err.msg}"
    return f"{type(err).__name__}: {err}"


# --- Hosted door access (the conductor's cycle record, code#16851) ---


def door_token(token_file: str) -> str:
    """The door caller token: $FLEET_CONDUCTOR_TOKEN, else the token
    file. Raises OSError when neither is available — an unauthenticated
    probe read is a probe error, never a verdict."""
    env = os.environ.get("FLEET_CONDUCTOR_TOKEN")
    if env and env.strip():
        return env.strip()
    return Path(token_file).expanduser().read_text().strip()


def fetch_door_cycles(door_url: str, token: str) -> list:
    """GET /cycles from the hosted door, bounded by DOOR_TIMEOUT_S.

    Returns the response's `cycles` rows. Raises OSError (transport,
    HTTP status) or ValueError (unparseable or misshaped body); the
    caller turns those into an error record, never a verdict."""
    url = f"{door_url.rstrip('/')}/cycles?limit={DOOR_CYCLES_LIMIT}"
    req = urllib.request.Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "User-Agent": DOOR_USER_AGENT,
        },
    )
    with urllib.request.urlopen(req, timeout=DOOR_TIMEOUT_S) as resp:
        body = json.loads(resp.read().decode("utf-8"))
    if not isinstance(body, dict) or not isinstance(body.get("cycles"), list):
        raise ValueError("door response has no 'cycles' list")
    return body["cycles"]


# What the door read can raise: transport/HTTP errors are OSError
# (URLError and HTTPError both subclass it, as does TimeoutError);
# a misshaped body is ValueError (JSONDecodeError subclasses it);
# a truncated or garbled HTTP response is http.client.HTTPException
# (IncompleteRead — seen live through a flaky proxy, 2026-12-01).
DOOR_ERRORS = (OSError, ValueError, http.client.HTTPException)


def describe_door_error(err: BaseException) -> str:
    if isinstance(err, urllib.error.HTTPError):
        return f"conductor door answered HTTP {err.code}"
    if isinstance(err, urllib.error.URLError):
        return f"conductor door unreachable: {err.reason}"
    return f"{type(err).__name__}: {err}"


def error_evaluation(threshold_hours: float, err: BaseException) -> dict:
    """Input that could not be read: no verdict, an error."""
    return {
        "status": "error",
        "age_hours": None,
        "threshold_hours": threshold_hours,
        "last_cycle": None,
        "reason": describe_error(err),
    }


def door_error_evaluation(threshold_hours: float, err: BaseException) -> dict:
    """The door could not be read: no verdict, an error."""
    return {
        "status": "error",
        "age_hours": None,
        "threshold_hours": threshold_hours,
        "last_cycle": None,
        "reason": describe_door_error(err),
    }


def find_tracking_issue() -> int | None:
    issues = gh_json(
        [
            "issue",
            "list",
            "--repo",
            TRACKING_REPO,
            "--state",
            "open",
            "--search",
            f'"{TRACKING_TITLE_PREFIX}" in:title',
            "--json",
            "number,title",
        ]
    )
    for issue in issues:  # type: ignore[union-attr]
        if issue["title"].startswith(TRACKING_TITLE_PREFIX):
            return issue["number"]
    return None


def apply_action(action: dict, ev: dict) -> None:
    if action["action"] == "file":
        args = [
            "issue",
            "create",
            "--repo",
            TRACKING_REPO,
            "--title",
            tracking_title(),
            "--body",
            tracking_body(ev),
        ]
        for label in TRACKING_LABELS:
            args += ["--label", label]
        gh(args)
    elif action["action"] == "update":
        gh(
            [
                "issue",
                "comment",
                str(action["issue"]),
                "--repo",
                TRACKING_REPO,
                "--body",
                f"Still silent at this pass: {tracking_body(ev)}",
            ]
        )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument(
        "--apply",
        action="store_true",
        help="file/update the tracking issue (default: observe only)",
    )
    parser.add_argument(
        "--threshold-hours",
        type=float,
        default=DEFAULT_THRESHOLD_HOURS,
        help="silence threshold in hours (default: %(default)s)",
    )
    parser.add_argument(
        "--door-url",
        default=os.environ.get("CONDUCTOR_URL", DEFAULT_DOOR_URL),
        help="hosted conductor door base URL (default: %(default)s)",
    )
    parser.add_argument(
        "--token-file",
        default=DEFAULT_TOKEN_FILE,
        help="door caller token file (default: %(default)s)",
    )
    parser.add_argument(
        "--log-file",
        help="path to the legacy laptop conductor-log.md "
        "(overrides the door read; the pre-#16851 source)",
    )
    parser.add_argument("--now", help="ISO8601 'now' (tests/dry-runs)")
    parser.add_argument("--fixture", help="offline fixture JSON (see module docstring)")
    args = parser.parse_args(argv)

    # Argument contract (#3352/#23851): nan/inf thresholds make
    # `age > threshold` always false and emit invalid JSON; empty
    # explicit values must not silently select another source.
    if not math.isfinite(args.threshold_hours) or args.threshold_hours <= 0:
        parser.error("--threshold-hours must be a finite number > 0")
    for flag, value in (
        ("--door-url", args.door_url),
        ("--token-file", args.token_file),
        ("--log-file", args.log_file),
        ("--fixture", args.fixture),
    ):
        if value is not None and not value.strip():
            parser.error(f"{flag} must not be empty")
    if args.now is not None:
        try:
            now = parse_ts(args.now)
        except ValueError:
            parser.error(f"--now must be ISO8601, got {args.now!r}")
    else:
        now = datetime.now(timezone.utc)

    fixture = None
    if args.fixture is not None:
        try:
            with open(args.fixture) as fh:
                fixture = json.load(fh)
        except (OSError, ValueError) as err:
            parser.error(f"--fixture is not readable JSON: {err}")
        if not isinstance(fixture, dict):
            parser.error("--fixture must be a JSON object")

    evaluation = None
    tracking = None
    dispatch = unavailable_dispatch_evidence("no dispatch evidence has been read yet")
    if fixture is not None:
        source = {"kind": "fixture"}
        try:
            if "door_cycles" in fixture:
                cycles = cycles_from_door_rows(fixture["door_cycles"])
                dispatch = dispatch_evidence(fixture["door_cycles"], now)
            else:
                raw_cycles = fixture.get("cycles", [])
                if not isinstance(raw_cycles, list) or not all(
                    isinstance(c, str) for c in raw_cycles
                ):
                    parser.error("--fixture cycles must be a list of ISO8601 strings")
                cycles = [parse_ts(c) for c in raw_cycles]
        except ValueError as err:
            parser.error(f"--fixture is malformed: {err}")
        if "door_cycles" not in fixture:
            dispatch = unavailable_dispatch_evidence(
                "fixture carries legacy cycle timestamps, not dispatch counts"
            )
        tracking = fixture.get("tracking")
        evaluation = evaluate(cycles, now, args.threshold_hours)
    elif args.log_file:
        source = {"kind": "log", "path": args.log_file}
        dispatch = unavailable_dispatch_evidence(
            "legacy conductor log has cycle timestamps, not dispatch counts"
        )
        try:
            log_text = Path(args.log_file).read_text()
        except OSError as err:
            # An unreadable log is a probe error, never a silence
            # verdict: the log host being down must not file issues.
            evaluation = error_evaluation(args.threshold_hours, err)
        else:
            try:
                tracking = find_tracking_issue()
            except PROBE_ERRORS as err:
                evaluation = error_evaluation(args.threshold_hours, err)
            else:
                evaluation = evaluate(
                    cycle_timestamps(log_text), now, args.threshold_hours
                )
    else:
        source = {"kind": "door", "url": args.door_url}
        try:
            rows = fetch_door_cycles(args.door_url, door_token(args.token_file))
            cycles = cycles_from_door_rows(rows)
            dispatch = dispatch_evidence(rows, now)
        except DOOR_ERRORS as err:
            # An unreadable door is a probe error, never a silence
            # verdict: the door being down must not file issues.
            evaluation = door_error_evaluation(args.threshold_hours, err)
            dispatch = unavailable_dispatch_evidence(describe_door_error(err))
        else:
            try:
                tracking = find_tracking_issue()
            except PROBE_ERRORS as err:
                evaluation = error_evaluation(args.threshold_hours, err)
            else:
                evaluation = evaluate(cycles, now, args.threshold_hours)

    actions = plan_actions(evaluation, tracking)
    apply_errors = []
    if args.apply and fixture is None and evaluation["status"] == "silent":
        for action in actions:
            if action["action"] == "none":
                continue
            try:
                apply_action(action, evaluation)
            except PROBE_ERRORS as err:
                apply_errors.append(
                    {"action": action["action"], "reason": describe_error(err)}
                )

    print(
        json.dumps(
            {
                "now": now.isoformat(),
                "source": source,
                "applied": bool(args.apply and fixture is None),
                "evaluation": evaluation,
                "dispatch_evidence": dispatch,
                "actions": actions,
                "apply_errors": apply_errors,
            },
            indent=2,
            allow_nan=False,
        )
    )
    # Silence is a finding, not a failure: a completed pass exits 0
    # whatever it found. A pass whose input could not be read, or
    # whose tracking write failed, exits 1 so a wired-in step cannot
    # read partial output as a clean pass.
    errored = apply_errors or evaluation["status"] == "error"
    return 1 if errored else 0


if __name__ == "__main__":
    sys.exit(main())
