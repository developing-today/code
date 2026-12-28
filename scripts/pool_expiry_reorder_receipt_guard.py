#!/usr/bin/env python3
"""Pool-expiry reorder-receipt guard (#18656).

Measured pool-expiry order findings may only change route order
with a receipt: fresh measurement, protected reserve last,
before/after order recorded, and a named rollback. A reorder on
stale or missing measurement is refused. Live wiring stays with
the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_MEASUREMENT_AGE_HOURS = 24.0


@dataclass(frozen=True)
class ReorderReceipt:
    pool_set: str
    measurement_age_hours: float = 2.0
    before_order: tuple = ("a", "b", "reserve")
    after_order: tuple = ("b", "a", "reserve")
    protected_reserve: str = "reserve"
    rollback_named: bool = True
    applied: bool = True


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.pool_set}:"
        if r.measurement_age_hours < 0:
            f.append(f"{p} measurement age cannot be negative")
        if r.applied and r.measurement_age_hours > MAX_MEASUREMENT_AGE_HOURS:
            f.append(
                f"{p} reorder applied on {r.measurement_age_hours}h-old measurement, over {MAX_MEASUREMENT_AGE_HOURS}h bound"
            )
        if not r.before_order or not r.after_order:
            f.append(f"{p} reorder receipt must record before and after order")
        if sorted(r.before_order) != sorted(r.after_order):
            f.append(f"{p} reorder changed the pool set, not just the order")
        if len(set(r.after_order)) != len(r.after_order):
            f.append(f"{p} after order contains a duplicate pool")
        if r.after_order and r.after_order[-1] != r.protected_reserve:
            f.append(
                f"{p} protected reserve {r.protected_reserve} is not last in after order"
            )
        if r.applied and r.before_order == r.after_order:
            f.append(f"{p} reorder claimed applied but order is unchanged")
        if r.applied and not r.rollback_named:
            f.append(f"{p} applied reorder names no rollback")
    return f


def _self_check():
    assert validate([ReorderReceipt("alternate")]) == []
    assert validate(
        [
            ReorderReceipt(
                "alternate",
                measurement_age_hours=72,
                after_order=("reserve", "a", "b"),
                rollback_named=False,
            )
        ]
    )
    print("pool_expiry_reorder_receipt_guard self-check OK")


if __name__ == "__main__":
    _self_check()
