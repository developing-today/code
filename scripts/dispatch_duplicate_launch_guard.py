#!/usr/bin/env python3
"""Guard core for #19567: duplicate/ambiguous dispatch launches.

Scheduled dispatch produced duplicate launch attempts for the same task
inside a short window, and prompt-POST timeouts were retried as fresh
launches without verifying whether the first session engaged. This core
judges a launch ledger: one task gets one live session per window, every
launch carries a claim and an idempotency key, and an ambiguous timeout
must be verified before any relaunch.
"""

from __future__ import annotations


def evaluate(launches, window_s=300):
    findings = []
    by_task = {}
    by_key = {}
    for launch in launches:
        task = launch.get("task_id")
        if not task:
            findings.append({"code": "launch-without-task", "task_id": None})
            continue
        by_task.setdefault(task, []).append(launch)
        if not launch.get("claim_id"):
            findings.append({"code": "launch-without-claim", "task_id": task})
        key = launch.get("idempotency_key")
        if not key:
            findings.append({"code": "missing-idempotency-key", "task_id": task})
        elif key in by_key and by_key[key] != launch.get("session_id"):
            findings.append({"code": "idempotency-key-replayed", "task_id": task})
        else:
            by_key[key] = launch.get("session_id")
    for task, rows in by_task.items():
        rows = sorted(rows, key=lambda r: r.get("launched_at", 0))
        for prev, cur in zip(rows, rows[1:]):
            gap = cur.get("launched_at", 0) - prev.get("launched_at", 0)
            if prev.get("session_id") != cur.get("session_id") and gap <= window_s:
                findings.append({"code": "duplicate-launch", "task_id": task})
            if prev.get("prompt_status") == "timeout" and not cur.get("verified_prior"):
                findings.append({"code": "ambiguous-timeout-relaunch", "task_id": task})
    return findings


def _self_check():
    ok = [
        {
            "task_id": "t1",
            "session_id": "s1",
            "launched_at": 0,
            "claim_id": "c1",
            "idempotency_key": "k1",
            "prompt_status": "acked",
        }
    ]
    assert evaluate(ok) == []
    dup = ok + [
        {
            "task_id": "t1",
            "session_id": "s2",
            "launched_at": 60,
            "claim_id": "c1",
            "idempotency_key": "k2",
            "prompt_status": "acked",
        }
    ]
    assert {f["code"] for f in evaluate(dup)} == {"duplicate-launch"}
    print("dispatch_duplicate_launch_guard self-check ok")


if __name__ == "__main__":
    _self_check()
