#!/usr/bin/env python3
"""Fleet content-creation throttle core (code#2227).

One shared account means one shared creation ceiling. Pure pacing
decisions over a reservation ledger: account/per-lane/bulk budgets,
minimum spacing, in-flight cap, verify-by-read outcome, circuit
breaker backoff, and the filing gap detector. Empty create output
is a failure, never a success.
"""

from __future__ import annotations
from dataclasses import dataclass

PER_MIN, PER_HOUR = 45, 300
PER_LANE_HOUR, RESERVE_HOUR = 50, 75  # reserve: priority breakage
BULK_PER_30M, MIN_GAP_S, MAX_INFLIGHT = 20, 1.0, 8


@dataclass(frozen=True)
class Entry:
    ts: float
    lane: str
    kind: str = "comment"
    bulk: bool = False


def _in(entries, now, window):
    return [e for e in entries if now - window < e.ts <= now]


def reserve(
    entries,
    *,
    now,
    lane,
    kind="comment",
    bulk=False,
    priority=False,
    inflight=0,
    last_post=None,
):
    """Return (allow|wait, reason, wait_seconds)."""
    if inflight >= MAX_INFLIGHT:
        return ("wait", "in-flight cap", 1.0)
    if last_post is not None and now - last_post < MIN_GAP_S:
        return ("wait", "minimum spacing", MIN_GAP_S - (now - last_post))
    if len(_in(entries, now, 60)) >= PER_MIN:
        return ("wait", "account per-minute budget", 60.0)
    hour = _in(entries, now, 3600)
    cap = PER_HOUR if priority else PER_HOUR - RESERVE_HOUR
    if len(hour) >= cap:
        return (
            "wait",
            "account hourly budget (reserve held)"
            if not priority
            else "account hourly budget",
            3600.0,
        )
    if sum(1 for e in hour if e.lane == lane) >= PER_LANE_HOUR and not priority:
        return ("wait", "per-lane hourly budget", 3600.0)
    if bulk and sum(1 for e in _in(entries, now, 1800) if e.bulk) >= BULK_PER_30M:
        return ("wait", "bulk window budget", 1800.0)
    return ("allow", "within budgets", 0.0)


def verify_outcome(stdout, *, nonce_found=False):
    """Success only when a read confirms the object exists."""
    text = (stdout or "").strip()
    if text and ("/" in text or text.lstrip("#").isdigit()):
        return "created"
    if nonce_found:
        return "verified_existing"
    return "failed"  # empty output created nothing we can prove


def breaker(failures, *, retry_after=None):
    """(action, wait_s): honour retry-after, else 60s doubling;
    after 5 failures stop creation for 15 minutes. Never spin."""
    if failures >= 5:
        return ("stop", 900.0)
    if retry_after:
        return ("wait", float(retry_after))
    return ("wait", 60.0 * (2 ** max(0, failures - 1)))


def gap_alert(*, queued_filing, last_creation, now):
    return bool(queued_filing) and now - last_creation > 300


if __name__ == "__main__":
    assert reserve([], now=1000, lane="a")[0] == "allow"
    assert verify_outcome("") == "failed"
    print("content_throttle self-check ok")
