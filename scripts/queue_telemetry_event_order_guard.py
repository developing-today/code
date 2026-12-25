#!/usr/bin/env python3
"""Queue telemetry event order guard (#16904).

Broker telemetry stamps only measure adoption (#4919) if the event
stream per task is ordered and terminal-once: completion before
claim, duplicate terminal events, stamps arriving after
completion, out-of-order sequence numbers, or a terminal event
with no preceding claim make the stamps unmeasurable and are
findings. Pure core; live broker telemetry stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

TERMINAL = ("completed", "failed", "cancelled")


@dataclass(frozen=True)
class Event:
    task_id: str
    kind: str  # claimed | stamped | completed | failed | cancelled
    seq: int
    at_s: int


def validate(items) -> list:
    f = []
    by_task = {}
    for e in items:
        by_task.setdefault(e.task_id, []).append(e)
    for task, events in by_task.items():
        p = f"{task}:"
        seqs = [e.seq for e in events]
        if seqs != sorted(seqs) or len(set(seqs)) != len(seqs):
            f.append(f"{p} telemetry sequence out of order or duplicated")
        kinds = [e.kind for e in events]
        terminals = [k for k in kinds if k in TERMINAL]
        if len(terminals) > 1:
            f.append(f"{p} duplicate terminal telemetry events {terminals}")
        if terminals and "claimed" not in kinds:
            f.append(f"{p} terminal event without preceding claim")
        if terminals and "claimed" in kinds:
            claim_at = min(e.at_s for e in events if e.kind == "claimed")
            term_at = min(e.at_s for e in events if e.kind in TERMINAL)
            if term_at < claim_at:
                f.append(f"{p} completion recorded before claim")
            late = [e for e in events if e.kind == "stamped" and e.at_s > term_at]
            if late:
                f.append(f"{p} telemetry stamp arrived after completion")
        if any(e.at_s < 0 for e in events):
            f.append(f"{p} event time cannot be negative")
    return f


def _sound():
    return [
        Event("t1", "claimed", 1, 10),
        Event("t1", "stamped", 2, 11),
        Event("t1", "completed", 3, 20),
    ]


def _self_check():
    assert validate(_sound()) == []
    assert validate(
        [
            Event("t1", "completed", 2, 5),
            Event("t1", "claimed", 1, 10),
            Event("t1", "failed", 3, 30),
            Event("t1", "stamped", 4, 40),
        ]
    )
    print("queue_telemetry_event_order_guard self-check OK")


if __name__ == "__main__":
    _self_check()
