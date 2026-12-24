"""Usage: queue_cutover_check.py {d1,legacy}. Only fixed, read-only SQL.

The three latest events must all qualify. An older success cannot mask a
partial run, a manual run, a missed timer or a stale watermark. This is a
snapshot check, not proof of the billing-cycle rollback retention period.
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
TASKS = """
SELECT id, priority, status,
       coalesce(last_error LIKE '%packet.priority%not on the design scale%',0) AS sparse,
       EXISTS(SELECT 1 FROM events e WHERE e.task_id=t.id AND kind='claimed') AS claimed
FROM tasks t WHERE id IN (28171,28513,28740,28856,28870) ORDER BY id
"""
# Correlate each release to subsequent claims and rejections. An earlier
# claim is not evidence that the current serving build accepts priority 15.
TRANSITIONS = """
SELECT task_id, id, unixepoch(created_at) AS ts, kind,
       CASE WHEN json_valid(detail) THEN
         json_extract(detail, '$.binding_id') IS NOT NULL END AS hosted_binding,
       CASE WHEN json_valid(detail) THEN
         json_extract(detail, '$.via')='claim_payload_quarantine' END AS claim_guard,
       CASE WHEN json_valid(detail) THEN
         json_extract(detail, '$.reason') LIKE '%not on the design scale%' END AS sparse
FROM events
WHERE task_id IN (28513,28740,28856,28870)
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
LEGACY = """
SELECT count(*), coalesce(max(unixepoch(created_at)),0),
       coalesce(sum(unixepoch(created_at) >= unixepoch()-2400),0)
FROM events WHERE worker_id='fleet-fetcher' AND kind='snapshot_refresh'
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
            checks["writes"] &= result.get("write_ok") is True and bool(
                re.fullmatch("[0-9a-f]{40}", head or "")
            )
            if index == 0:
                snap = snapshots.get(repo, {})
                fetched = snap.get("fetched")
                newer_hook = (
                    snap.get("fetch_source") == "webhook"
                    and isinstance(fetched, (int, float))
                    and fetched > row["ts"]
                    and bool(re.fullmatch("[0-9a-f]{40}", snap.get("head_sha") or ""))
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
        f"latest refresh {age}s old"
        if isinstance(age, int)
        else "no refresh events"
    )
    return (
        "Pending three fresh systemd refreshes on D1 — failed checks: "
        + (", ".join(failed) if failed else "none named")
        + f" ({age_text}, events={report.get('events', 0)})"
    )


def main(argv=None):
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("plane", choices=("d1", "legacy"))
    plane = parser.parse_args(argv).plane
    cf = os.environ.get("CLOUDFLARE_API_TOKEN")
    turso = os.environ.get("TURSO_FLEET_QUEUE_RW_TOKEN")
    missing = []
    if not cf:
        missing.append("CLOUDFLARE_API_TOKEN")
    if plane == "legacy" and not turso:
        missing.append("TURSO_FLEET_QUEUE_RW_TOKEN")
    if missing:
        # Name the missing secret(s) (#30093): the bare "Missing Actions
        # credential" left operators guessing which of the two to
        # provision. Names only — never values.
        sys.exit(
            "Missing Actions credential(s) for "
            + plane
            + ": "
            + ", ".join(missing)
            + " (provision in the pm-store-migrations environment / repo secrets)"
        )
    if plane == "d1":

        def read(sql):
            return parity._read_d1(sql, cf)

        print("incident_tasks", json.dumps(read(TASKS)))
        for event in read(TRANSITIONS):
            print("incident_event", json.dumps(event))
        print("drain_cursors", json.dumps(read(DRAIN)))
        report = evidence(read)
        print("snapshot_checks", json.dumps(report))
        if not report["recent_timer_series"]:
            sys.exit(failure_summary(report))
    else:
        ((count, last, recent),) = parity._read_turso(LEGACY, turso)
        print(
            "legacy_refreshes",
            int(count),
            "latest_epoch",
            int(last),
            "in_last_40_minutes",
            int(recent),
            flush=True,
        )
        tokens = {parity.D1_TOKEN_SECRET: cf, parity.TURSO_TOKEN_SECRET: turso}
        report = parity.build_report(secret_get=tokens.__getitem__)
        for key in ("comparison", "task_identity", "lease_identity", "ledger_identity"):
            print(key, json.dumps(report[key]))
        if int(recent):
            sys.exit("Legacy snapshot writer still active")


if __name__ == "__main__":
    try:
        main()
    except parity.ParityError as exc:
        sys.exit(str(exc))
