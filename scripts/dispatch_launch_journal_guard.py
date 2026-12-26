#!/usr/bin/env python3
"""Dispatch launch journal guard (#19567).

Every scheduled dispatch launch must leave a journal receipt bound
to its task and session, so a fleet-wide launch failure is
attributable instead of silent: a launch without a receipt, a
receipt without task/session binding, a stale receipt presented
as fresh, a failed launch journaled as success, or duplicate
receipt ids are findings. Pure core; the live amd-6 dispatch
stack stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_RECEIPT_AGE_S = 900


@dataclass(frozen=True)
class Receipt:
    launch_id: str
    task_id: str = "task-1"
    session_id: str = "sess-1"
    receipt_written: bool = True
    launch_outcome: str = "launched"  # launched | failed
    journaled_outcome: str = "launched"
    age_s: int = 60
    presented_fresh: bool = True


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"{r.launch_id}:"
        if r.launch_id in seen:
            f.append(f"{p} duplicate receipt id")
        seen.add(r.launch_id)
        if not r.receipt_written:
            f.append(f"{p} launch without journal receipt")
        if not r.task_id or not r.session_id:
            f.append(f"{p} receipt missing task/session binding")
        if r.journaled_outcome != r.launch_outcome:
            f.append(
                f"{p} launch outcome {r.launch_outcome} journaled as "
                f"{r.journaled_outcome}"
            )
        if r.age_s > MAX_RECEIPT_AGE_S and r.presented_fresh:
            f.append(f"{p} stale receipt ({r.age_s}s) presented as fresh")
        if r.age_s < 0:
            f.append(f"{p} receipt age cannot be negative")
    return f


def _sound():
    return Receipt("launch-1")


def _self_check():
    assert validate([_sound()]) == []
    assert validate(
        [
            Receipt("launch-1", "", "", False, "failed", "launched", 99999, True),
            Receipt("launch-1"),
        ]
    )
    print("dispatch_launch_journal_guard self-check OK")


if __name__ == "__main__":
    _self_check()
