#!/usr/bin/env python3
"""Grant vesting reconciler core (code#2295 slice).

#2295 asks for a grant vesting reconciler plus a
control-plane<->ledger drift alarm.  The live wiring (grant service
#2294, ledger reads) stays with the umbrella; this pure core owns
the arithmetic and the alarm decision: how much of a grant has
vested at a given time (cliff, then linear), and whether the
control-plane total and the ledger total agree.  Any nonzero drift
alarms -- a tolerance would silently absorb exactly the small,
steady leaks a reconciler exists to catch -- and a negative or
over-total vested figure is invalid input, not a rounding case.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Grant:
    grant_id: str
    total: int
    start: int
    cliff: int
    end: int

    def __post_init__(self) -> None:
        if not self.grant_id:
            raise ValueError("grant needs an id")
        if self.total <= 0:
            raise ValueError(f"{self.grant_id}: total must be positive")
        if not self.start <= self.cliff <= self.end or self.end == self.start:
            raise ValueError(
                f"{self.grant_id}: need start <= cliff <= end, end > start"
            )


def vested(grant: Grant, at: int) -> int:
    """Amount vested at time `at` (same units as start/cliff/end)."""
    if at < grant.cliff:
        return 0
    if at >= grant.end:
        return grant.total
    # Linear from start; the cliff only gates when vesting begins
    # to be recognised, it does not restart the schedule.
    return grant.total * (at - grant.start) // (grant.end - grant.start)


def reconcile(grants: list[Grant], at: int, ledger_vested: dict[str, int]) -> dict:
    """Compare control-plane vested totals against the ledger's."""
    drift: dict[str, int] = {}
    missing: list[str] = []
    for grant in grants:
        expected = vested(grant, at)
        if grant.grant_id not in ledger_vested:
            missing.append(grant.grant_id)
            continue
        actual = ledger_vested[grant.grant_id]
        if actual < 0 or actual > grant.total:
            raise ValueError(f"{grant.grant_id}: ledger vested out of range")
        if actual != expected:
            drift[grant.grant_id] = actual - expected
    unknown = sorted(set(ledger_vested) - {g.grant_id for g in grants})
    return {
        "alarm": bool(drift or missing or unknown),
        "drift": drift,
        "missing_from_ledger": sorted(missing),
        "unknown_in_ledger": unknown,
    }
