#!/usr/bin/env python3
"""Restic check-outcome guard (#19725).

Repeated OpenCode DB R2 restic-check failures need outcome
classification, not a bare red/green: a pass requires exit 0, a
snapshot id, and a fresh check age; failures carry a named kind;
the same failure repeating escalates; prune never runs after a
failed check. Live wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_CHECK_AGE_HOURS = 48.0
ESCALATE_AFTER_REPEATS = 3
FAILURE_KINDS = {
    "lock",
    "repo-missing",
    "credentials",
    "timeout",
    "corruption",
    "network",
}


@dataclass(frozen=True)
class ResticCheck:
    repo: str
    exit_code: int = 0
    snapshot_id: str = "snap-1"
    age_hours: float = 6.0
    failure_kind: str = ""
    consecutive_same_failures: int = 0
    escalated: bool = False
    prune_ran: bool = False
    reported_healthy: bool = True


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"{r.repo}:"
        if r.repo in seen:
            f.append(f"{p} duplicate check record for repo")
        seen.add(r.repo)
        if r.age_hours < 0:
            f.append(f"{p} check age cannot be negative")
        passed = r.exit_code == 0
        if passed and not r.snapshot_id:
            f.append(f"{p} passing check names no snapshot id")
        if passed and r.age_hours > MAX_CHECK_AGE_HOURS:
            f.append(
                f"{p} last passing check {r.age_hours}h old, over {MAX_CHECK_AGE_HOURS}h bound"
            )
        if not passed and r.failure_kind not in FAILURE_KINDS:
            f.append(
                f"{p} failed check has unnamed/unknown failure kind {r.failure_kind!r}"
            )
        if r.consecutive_same_failures >= ESCALATE_AFTER_REPEATS and not r.escalated:
            f.append(
                f"{p} same failure {r.consecutive_same_failures}x without escalation"
            )
        if not passed and r.prune_ran:
            f.append(f"{p} prune ran after a failed check")
        if not passed and r.reported_healthy:
            f.append(f"{p} repo reported healthy while its check is failing")
    return f


def _self_check():
    assert validate([ResticCheck("opencode-db")]) == []
    assert validate(
        [
            ResticCheck(
                "opencode-db",
                exit_code=1,
                failure_kind="lock",
                consecutive_same_failures=4,
                prune_ran=True,
            )
        ]
    )
    print("restic_check_outcome_guard self-check OK")


if __name__ == "__main__":
    _self_check()
