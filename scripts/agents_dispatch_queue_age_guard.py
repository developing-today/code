#!/usr/bin/env python3
"""agents dispatch queue-age guard (#28781).

Queued dispatch work must not age silently: tasks past the age bound
need escalation, claims need a fresh heartbeat, parked tasks need a
reason, and repeated dispatches of one task must be named, not hidden.
"""

from __future__ import annotations

import sys

MAX_DISPATCHES = 3


def validate_queue(
    tasks: list, now: int, max_age_s: int, max_heartbeat_age_s: int = 1800
) -> list[str]:
    errors: list[str] = []
    if max_age_s <= 0:
        errors.append("max_age_s must be positive")
    seen: set = set()
    for task in tasks:
        tid = task.get("id")
        if tid in seen:
            errors.append(f"duplicate task id {tid!r}")
        seen.add(tid)
        state = task.get("state")
        if state in ("done", "cancelled"):
            continue
        queued_at = task.get("queued_at")
        if not isinstance(queued_at, (int, float)):
            errors.append(f"task {tid!r} queued_at unknown")
        elif queued_at > now:
            errors.append(f"task {tid!r} queued_at is in the future")
        elif (
            state == "queued"
            and now - queued_at > max_age_s
            and not task.get("escalated")
        ):
            errors.append(f"task {tid!r} queued past age bound unescalated")
        if state == "claimed":
            beat = task.get("claim_heartbeat_at")
            if not isinstance(beat, (int, float)):
                errors.append(f"task {tid!r} claimed without heartbeat")
            elif now - beat > max_heartbeat_age_s:
                errors.append(f"task {tid!r} claim heartbeat stale")
        if state == "parked" and not task.get("parked_reason"):
            errors.append(f"task {tid!r} parked without a reason")
        dispatches = task.get("dispatch_count", 1)
        if not isinstance(dispatches, int) or dispatches < 0:
            errors.append(f"task {tid!r} dispatch_count invalid")
        elif dispatches > MAX_DISPATCHES and not task.get("escalated"):
            errors.append(f"task {tid!r} dispatched {dispatches}x unescalated")
    return errors


def main() -> int:
    tasks = [
        {"id": 1, "state": "queued", "queued_at": 900, "dispatch_count": 1},
        {
            "id": 2,
            "state": "claimed",
            "queued_at": 800,
            "claim_heartbeat_at": 990,
            "dispatch_count": 1,
        },
    ]
    errs = validate_queue(tasks, now=1000, max_age_s=3600)
    print("agents_dispatch_queue_age_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
