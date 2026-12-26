#!/usr/bin/env python3
"""Guard for id full-tier CI run bookkeeping (code#29822).

The full-tier `id` workflow is slow; stale pending runs and success
claims against old heads have repeatedly masked the real state.
Findings are named, never silently accepted.
"""

from __future__ import annotations

MAX_PENDING_AGE_S = 6 * 3600
MAX_SUCCESS_HEAD_AGE_S = 24 * 3600


def evaluate(runs: list[dict], now: float) -> list[str]:
    findings: list[str] = []
    pending = [r for r in runs if r.get("status") in ("queued", "in_progress")]
    if len(pending) > 1:
        findings.append("duplicate-pending-full-tier-runs")
    for r in pending:
        age = now - float(r.get("created_at", now))
        if age > MAX_PENDING_AGE_S:
            findings.append(f"stale-pending-run:{r.get('id')}")
        if not r.get("head_sha"):
            findings.append(f"pending-run-without-head:{r.get('id')}")
    successes = [r for r in runs if r.get("conclusion") == "success"]
    failures = [r for r in runs if r.get("conclusion") == "failure"]
    if failures and not successes:
        findings.append("no-terminal-success-on-record")
    for r in successes:
        age = now - float(r.get("created_at", now))
        if age > MAX_SUCCESS_HEAD_AGE_S and not pending:
            findings.append("success-too-old-to-certify-main")
            break
    for r in failures:
        if not r.get("tracked_issue"):
            findings.append(f"untracked-terminal-failure:{r.get('id')}")
    return findings


def _self_check() -> None:
    now = 1_000_000.0
    assert (
        evaluate([{"id": 1, "conclusion": "success", "created_at": now - 60}], now)
        == []
    )
    assert "stale-pending-run:2" in evaluate(
        [
            {
                "id": 2,
                "status": "in_progress",
                "created_at": now - MAX_PENDING_AGE_S - 1,
                "head_sha": "abc",
            }
        ],
        now,
    )


if __name__ == "__main__":
    _self_check()
    print("id_full_tier_run_guard self-check ok")
