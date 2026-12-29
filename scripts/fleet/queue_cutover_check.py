"""Usage: queue_cutover_check.py {d1,timer}. Fixed read-only D1 queries.

D1 is the sole live store (#22556). Webhooks advance snapshot heads.
The separate timer diagnostic still requires three real systemd ticks.
"""

import argparse
import json
import os
import re
import sys

import queue_state_parity as parity

REPOS = {
    "developing-today/code",
    "developing-today-forks/opencode",
    "developing-today-forks/openchamber",
    "dezren39/darwin-nix",
}
# Keep the original incident and the follow-up priority 15 and 60 rows
# visible after release, including the task waiting for an external event.
INCIDENT_IDS = "(28171,28513,28740,28822,28850,28851,28856,28870)"
TASKS = f"""
SELECT id, priority, status,
       coalesce(last_error LIKE '%packet.priority%not on the design scale%',0) AS sparse,
       EXISTS(SELECT 1 FROM events e WHERE e.task_id=t.id AND kind='claimed') AS claimed,
       CASE WHEN json_valid(ready_condition)
            THEN json_extract(ready_condition, '$.kind')='external' END AS external_wait,
       EXISTS(SELECT 1 FROM leases l WHERE l.task_id=t.id) AS leased,
       (SELECT max(id) FROM events e WHERE e.task_id=t.id AND kind='claimed') AS last_claim,
       (SELECT max(id) FROM events e WHERE e.task_id=t.id AND kind='unblocked') AS last_release,
       (SELECT max(id) FROM events e WHERE e.task_id=t.id AND kind='blocked') AS last_block
FROM tasks t WHERE id IN {INCIDENT_IDS}
   OR (status='blocked' AND priority BETWEEN 1 AND 999
       AND instr(last_error,'quarantined by claim path')=1
       AND instr(last_error,'packet.priority')>0
       AND instr(last_error,'not on the design scale')>0)
ORDER BY id LIMIT 100
"""
# Correlate each release to subsequent claims and rejections. An earlier
# claim is not evidence that the current serving build accepts priority 15 or 60.
TRANSITIONS = f"""
SELECT task_id, id, unixepoch(created_at) AS ts, kind,
       CASE WHEN json_valid(detail) THEN
         json_extract(detail, '$.binding_id') IS NOT NULL END AS hosted_binding,
       CASE WHEN json_valid(detail) THEN
         json_extract(detail, '$.via')='claim_payload_quarantine' END AS claim_guard,
       CASE WHEN json_valid(detail) THEN
         json_extract(detail, '$.reason') LIKE '%not on the design scale%' END AS sparse
FROM events
WHERE task_id IN {INCIDENT_IDS}
  AND created_at >= '2026-12-24'
  AND kind IN ('unblocked','blocked','claimed','parked','completed')
ORDER BY id DESC LIMIT 24
"""
DRAIN = """
SELECT count(*) AS signals,
       max(CASE WHEN key LIKE 'drain:%' THEN unixepoch(updated_at) END) AS latest_cursor,
       sum(key LIKE 'drain-due:%') AS due
FROM agent_watermarks WHERE key LIKE 'drain:%' OR key LIKE 'drain-due:%'
"""
REFRESH = """
SELECT unixepoch(created_at) AS ts, detail
FROM events WHERE worker_id='fleet-fetcher' AND kind='snapshot_refresh'
ORDER BY id DESC LIMIT 3
"""
WATERMARK = """
SELECT unixepoch() AS now, updated_at AS stamp
FROM agent_watermarks WHERE key='fetcher:last_run'
"""
SNAPSHOTS = """
SELECT repo, head_sha, fetch_source, unixepoch(fetched_at) AS fetched
FROM agent_repo_snapshots
"""
# Compare leases and tasks in one SQLite read snapshot during live traffic.
LEASES = """
SELECT
 (SELECT count(*) FROM tasks WHERE status='claimed') AS claimed,
 (SELECT count(*) FROM leases) AS leases,
 (SELECT count(*) FROM tasks t LEFT JOIN leases l ON l.task_id=t.id
  WHERE t.status='claimed' AND (l.task_id IS NULL OR l.worker_id IS NOT t.worker_id
      OR l.lease_until IS NOT t.lease_until)) AS missing_or_mismatched,
 (SELECT count(*) FROM leases l LEFT JOIN tasks t ON l.task_id=t.id
  WHERE t.status IS NOT 'claimed') AS orphaned
"""
QUARANTINES = """
SELECT priority, count(*) AS blocked,
       sum(CASE WHEN json_valid(ready_condition) THEN
         CASE WHEN json_extract(ready_condition, '$.kind') = 'external' THEN 1 ELSE 0 END
         ELSE 0 END) AS external_waits
FROM tasks WHERE status='blocked' AND priority BETWEEN 1 AND 999
  AND instr(last_error, 'quarantined by claim path') = 1
  AND instr(last_error, 'packet.priority') > 0
  AND instr(last_error, 'not on the design scale') > 0
GROUP BY priority ORDER BY priority
"""


CHECK_KEYS = ("cadence", "systemd", "writes", "watermarks", "heads")


def evidence(read):
    events = read(REFRESH)
    snapshots = {s["repo"]: s for s in read(SNAPSHOTS)}
    watermark = read(WATERMARK)
    if not watermark or not events:
        return {"recent_timer_series": False, "events": len(events)}
    times = [row["ts"] for row in events]
    now = watermark[0]["now"]
    if not all(type(t) is int for t in [now, *times]):
        return {"recent_timer_series": False, "events": len(events)}
    checks = {
        "events": len(times),
        "latest_age_seconds": now - times[0],
        "cadence": len(times) == 3
        and 0 <= now - times[0] <= 900
        and all(480 <= a - b <= 720 for a, b in zip(times, times[1:])),
        "systemd": True,
        "writes": True,
        "watermarks": True,
        "heads": True,
    }
    for index, row in enumerate(events):
        # A malformed/non-object detail is a failed tick, not a
        # crash (#30093): json.loads raising here hid which check
        # failed behind a traceback. {} fails systemd/writes/
        # watermarks below by name.
        try:
            detail = json.loads(row["detail"])
        except (TypeError, ValueError):
            detail = {}
        if not isinstance(detail, dict):
            detail = {}
        checks["systemd"] &= detail.get("systemd_invocation") is True
        checks["watermarks"] &= detail.get("watermark_current") is True
        if index == 0:
            checks["watermarks"] &= detail.get("at") == watermark[0]["stamp"]
        repos = detail.get("repos", {})
        if not isinstance(repos, dict):
            repos = {}
        for repo in REPOS:
            result = repos.get(repo, {})
            if not isinstance(result, dict):
                result = {}
            head = result.get("head_sha")
            checks["writes"] &= result.get("write_ok") is True and valid_head(head)
            if index == 0:
                snap = snapshots.get(repo, {})
                fetched = snap.get("fetched")
                newer_hook = (
                    snap.get("fetch_source") == "webhook"
                    and isinstance(fetched, (int, float))
                    and fetched > row["ts"]
                    and valid_head(snap.get("head_sha"))
                )
                checks["heads"] &= newer_hook or (
                    snap.get("head_sha") == head and snap.get("fetched") == row["ts"]
                )
    checks["recent_timer_series"] = all(checks[key] for key in CHECK_KEYS)
    return checks


def failure_summary(report):
    """Name the failed sub-checks (#30093).

    The bare "Pending three fresh systemd refreshes on D1" hid
    whether the blocker was staleness (cadence), systemd provenance,
    repo writes, watermarks, or snapshot heads — operators had to
    re-read the JSON line above the error to tell a dead laptop
    timer from a write-path break.
    """
    failed = [key for key in CHECK_KEYS if not report.get(key)]
    age = report.get("latest_age_seconds")
    age_text = (
        f"latest refresh {age}s old" if isinstance(age, int) else "no refresh events"
    )
    return (
        "Pending three fresh systemd refreshes on D1 — failed checks: "
        + (", ".join(failed) if failed else "none named")
        + f" ({age_text}, events={report.get('events', 0)})"
    )


def valid_head(value):
    return (
        isinstance(value, str)
        and re.fullmatch("[0-9a-f]{40}", value) is not None
        and value != "0" * 40
    )


def live_checks(read):
    # A webhook can leave the PR and issue lists stale. Report only head
    # coverage here. The independent timer report retains its stronger checks.
    snapshots = {s["repo"]: s for s in read(SNAPSHOTS)}
    missing = sorted(
        repo
        for repo in REPOS
        if not valid_head(snapshots.get(repo, {}).get("head_sha"))
    )
    (lease,) = read(LEASES)
    return {
        "leases": lease,
        "missing_heads": missing,
        "sparse_quarantines": read(QUARANTINES),
        "consistent": not missing
        and not lease["missing_or_mismatched"]
        and not lease["orphaned"]
        and lease["claimed"] == lease["leases"],
    }


def main(argv=None):
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("plane", choices=("d1", "timer"))
    plane = parser.parse_args(argv).plane
    cf = os.environ.get("CLOUDFLARE_API_TOKEN")
    if not cf:
        sys.exit("Missing Actions credential CLOUDFLARE_API_TOKEN")

    def read(sql):
        try:
            return parity._read_d1(sql, cf)
        except parity.ParityError as exc:
            labels = {
                TASKS: "tasks",
                TRANSITIONS: "transitions",
                DRAIN: "drain",
                REFRESH: "refresh",
                WATERMARK: "watermark",
                SNAPSHOTS: "heads",
                LEASES: "lease consistency",
                QUARANTINES: "quarantines",
            }
            raise parity.ParityError(f"{labels.get(sql, 'unknown')}: {exc}") from None

    if plane == "d1":
        for task in read(TASKS):
            print("incident_task", json.dumps(task))
        for event in read(TRANSITIONS):
            print("incident_event", json.dumps(event))
        print("drain_cursors", json.dumps(read(DRAIN)))
        live = live_checks(read)
        print("live_queue", json.dumps(live))
        if not live["consistent"]:
            sys.exit("D1 lease or snapshot head check failed")
        if any(
            row["blocked"] > row["external_waits"] for row in live["sparse_quarantines"]
        ):
            print("::warning::In-range priorities still have sparse-scale quarantines")
        elif live["sparse_quarantines"]:
            print("Only external waits retain the historical sparse priority error")
    report = evidence(read)
    print("snapshot_checks", json.dumps(report))
    if not report["recent_timer_series"]:
        if plane == "timer":
            sys.exit(failure_summary(report))
        print("::warning::" + failure_summary(report))


if __name__ == "__main__":
    try:
        main()
    except parity.ParityError as exc:
        sys.exit(str(exc))
