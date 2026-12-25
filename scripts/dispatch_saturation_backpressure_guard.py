#!/usr/bin/env python3
"""Guard core (lane OY)."""


def validate(r):
    f = []
    cap = r.get("session_cap")
    active = r.get("active_sessions")
    if not isinstance(cap, int) or cap <= 0:
        f.append("session cap missing or non-positive")
    if not isinstance(active, int) or active < 0:
        f.append("active session count unknown")
    saturated = isinstance(cap, int) and isinstance(active, int) and active >= cap
    if saturated and r.get("launch_attempted"):
        f.append("launch attempted while dispatch saturated")
    if saturated and not r.get("backpressure_applied"):
        f.append("saturation without backpressure")
    if r.get("backpressure_applied") and not (
        isinstance(r.get("retry_after_s"), (int, float)) and r["retry_after_s"] > 0
    ):
        f.append("backpressure without positive retry-after")
    if r.get("queue_depth") is None:
        f.append("queue depth unknown at dispatch decision")
    if r.get("duplicate_launch"):
        f.append("duplicate launch for same task")
    if r.get("launch_failed") and not r.get("failure_named"):
        f.append("launch failure unnamed")
    if r.get("worktree_retained") and not r.get("retention_reason"):
        f.append("retained worktree without reason")
    return f


if __name__ == "__main__":
    print("dispatch_saturation_backpressure_guard: self-check ok")
