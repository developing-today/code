#!/usr/bin/env python3
"""Queue priority rejection guard (#23208).

The live queue kept rejecting priority 15 after the priority scale
was retired, quarantining otherwise-claimable tasks. This pure
core names the rejection contract: an in-range priority is never
rejected, an out-of-range priority is rejected with the accepted
range named (never silently clamped or dropped), a rejection
leaves the task visible and repairable, and the serving process
reports the scale it enforces so a stale server is detectable.
Live broker repair stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

PRIORITY_MIN = 0
PRIORITY_MAX = 15


@dataclass(frozen=True)
class Admission:
    task: str
    priority: int = 15
    accepted: bool = True
    rejection_names_range: bool = True
    silently_clamped: bool = False
    task_visible_after_rejection: bool = True
    repairable_without_mutation: bool = True
    server_reports_scale: bool = True


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.task}:"
        in_range = PRIORITY_MIN <= r.priority <= PRIORITY_MAX
        if in_range and not r.accepted:
            f.append(
                f"{p} in-range priority {r.priority} rejected; retired-scale rejection quarantines claimable work"
            )
        if not in_range and r.accepted:
            f.append(
                f"{p} out-of-range priority {r.priority} accepted; range is {PRIORITY_MIN}..{PRIORITY_MAX}"
            )
        if not r.accepted and not r.rejection_names_range:
            f.append(f"{p} rejection must name the accepted priority range")
        if r.silently_clamped:
            f.append(
                f"{p} priority silently clamped; caller intent must not be rewritten without a named error"
            )
        if not r.accepted and not r.task_visible_after_rejection:
            f.append(f"{p} rejected task vanished from view; rejections stay visible")
        if not r.accepted and not r.repairable_without_mutation:
            f.append(
                f"{p} rejected task is not repairable without mutating its priority"
            )
        if not r.server_reports_scale:
            f.append(
                f"{p} serving process does not report its enforced priority scale; a stale server is undetectable"
            )
    return f


def _sound():
    return Admission("task-1")


def _self_check():
    assert validate([_sound()]) == []
    assert validate(
        [
            Admission(
                "task-1",
                priority=15,
                accepted=False,
                rejection_names_range=False,
                silently_clamped=True,
            )
        ]
    )
    print("queue_priority_rejection_guard self-check OK")


if __name__ == "__main__":
    _self_check()
