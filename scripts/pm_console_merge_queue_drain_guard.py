#!/usr/bin/env python3
"""pm-console merge-queue drain guard (#13126).

pm-console stopped taking merges; the freshness, stale-deploy, and
sync-block slices cover its checkout state. This core names the
queue-drain contract: a non-empty queue with zero merges in the
window is named, the oldest queued item's age is bounded, a
head-of-line block carries a reason, and merges never skip the
head silently. Live console repair stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_OLDEST_AGE_HOURS = 24


@dataclass(frozen=True)
class MergeQueue:
    console: str
    queued: int = 2
    merges_in_window: int = 3
    oldest_age_hours: float = 2.0
    head_blocked: bool = False
    head_block_reason: str = ""
    skipped_head_silently: bool = False


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.console}:"
        if r.queued < 0 or r.merges_in_window < 0:
            f.append(f"{p} queue counts cannot be negative")
        if r.queued > 0 and r.merges_in_window == 0:
            f.append(
                f"{p} {r.queued} item(s) queued and zero merges in window; queue is not draining"
            )
        if r.oldest_age_hours < 0:
            f.append(f"{p} oldest queued age cannot be negative")
        if r.queued > 0 and r.oldest_age_hours > MAX_OLDEST_AGE_HOURS:
            f.append(
                f"{p} oldest queued item {r.oldest_age_hours}h old exceeds {MAX_OLDEST_AGE_HOURS}h bound"
            )
        if r.head_blocked and not r.head_block_reason.strip():
            f.append(f"{p} head-of-line blocked with no recorded reason")
        if r.skipped_head_silently:
            f.append(f"{p} merges skipped the queue head without a recorded reason")
    return f


def _self_check():
    assert validate([MergeQueue("pm-console")]) == []
    assert validate(
        [
            MergeQueue(
                "pm-console", merges_in_window=0, oldest_age_hours=72, head_blocked=True
            )
        ]
    )
    print("pm_console_merge_queue_drain_guard self-check OK")


if __name__ == "__main__":
    _self_check()
