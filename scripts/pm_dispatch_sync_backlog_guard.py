#!/usr/bin/env python3
"""pm-dispatch sync-backlog guard (#6992).

While POST /v1/sessions and /v1/tasks answer 502 the daily sync
backlog grows; recovery is not one lucky response. The backlog
age is bounded and escalated, recovery requires both a session
and a task success, the backlog drains oldest-first, and no item
is dispatched twice after recovery. Live wiring stays with the
umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_BACKLOG_AGE_HOURS = 24.0
ESCALATE_AFTER_502_STREAK = 3


@dataclass(frozen=True)
class SyncBacklog:
    upstream: str
    backlog_items: int = 0
    oldest_age_hours: float = 0.0
    consecutive_502: int = 0
    escalated: bool = False
    session_probe_ok: bool = True
    task_probe_ok: bool = True
    reported_recovered: bool = False
    drain_oldest_first: bool = True
    duplicate_dispatches: int = 0


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.upstream}:"
        if r.backlog_items < 0 or r.oldest_age_hours < 0 or r.consecutive_502 < 0:
            f.append(f"{p} backlog counts/ages cannot be negative")
        if (
            r.backlog_items > 0
            and r.oldest_age_hours > MAX_BACKLOG_AGE_HOURS
            and not r.escalated
        ):
            f.append(
                f"{p} oldest backlog item {r.oldest_age_hours}h over {MAX_BACKLOG_AGE_HOURS}h bound without escalation"
            )
        if r.consecutive_502 >= ESCALATE_AFTER_502_STREAK and not r.escalated:
            f.append(f"{p} {r.consecutive_502} consecutive 502s without escalation")
        if r.reported_recovered and not (r.session_probe_ok and r.task_probe_ok):
            f.append(
                f"{p} reported recovered without both session and task probe success"
            )
        if r.backlog_items > 0 and not r.drain_oldest_first:
            f.append(f"{p} backlog is not draining oldest-first")
        if r.duplicate_dispatches > 0:
            f.append(
                f"{p} {r.duplicate_dispatches} duplicate dispatches after recovery"
            )
        if r.backlog_items == 0 and r.oldest_age_hours > 0:
            f.append(f"{p} empty backlog still reports an oldest-item age")
    return f


def _self_check():
    assert validate([SyncBacklog("pm-dispatch")]) == []
    assert validate(
        [
            SyncBacklog(
                "pm-dispatch",
                backlog_items=9,
                oldest_age_hours=72,
                consecutive_502=5,
                task_probe_ok=False,
                reported_recovered=True,
                duplicate_dispatches=1,
            )
        ]
    )
    print("pm_dispatch_sync_backlog_guard self-check OK")


if __name__ == "__main__":
    _self_check()
