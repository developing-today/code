#!/usr/bin/env python3
"""Mesh restore-verification rotation core (#13463).

Backup-verified is not restore-verified: one leg's restore
verification per week, cycling every leg across all three
stores (R2, laptop, Drive) so every store's copy of every leg
is restore-proven at least quarterly.  A failed or overdue
verification is a watchdog failure naming the leg and store;
a leg with no verification on record is overdue, never a pass.
Pure decision core; schedule/watchdog wiring stays with the
umbrella (registry row lands with that wiring).
"""

from __future__ import annotations

from dataclasses import dataclass, field

STORES = ("r2", "laptop", "drive")
WEEK_SECONDS = 7 * 24 * 3600
QUARTER_SECONDS = 13 * WEEK_SECONDS


@dataclass(frozen=True)
class Slot:
    leg: str
    store: str


def rotation(legs) -> list:
    """Deterministic weekly cycle: legs sorted, stores rotate
    per leg so consecutive weeks never repeat a store for the
    same leg and the full cycle covers leg x store."""
    legs = sorted(set(legs))
    slots = []
    for i, leg in enumerate(legs):
        for j, store in enumerate(STORES):
            slots.append(Slot(leg, STORES[(i + j) % len(STORES)]))
    # interleave so each week is a different leg where possible
    slots.sort(key=lambda s: (STORES.index(s.store), s.leg))
    return slots


def due_slot(legs, week_index: int) -> Slot:
    slots = rotation(legs)
    if not slots:
        raise ValueError("no legs in mesh")
    return slots[week_index % len(slots)]


@dataclass
class Ledger:
    # (leg, store) -> (verified_at, ok)
    records: dict = field(default_factory=dict)

    def record(self, leg: str, store: str, *, at: int, ok: bool) -> None:
        if store not in STORES:
            raise ValueError(f"unknown store: {store}")
        self.records[(leg, store)] = (at, ok)


def watchdog_findings(ledger: Ledger, legs, *, now: int) -> list:
    """Per leg x store: missing, failed, or older than a
    quarter is a named watchdog failure."""
    findings = []
    for leg in sorted(set(legs)):
        for store in STORES:
            rec = ledger.records.get((leg, store))
            if rec is None:
                findings.append(f"{leg}/{store}: never restore-verified")
                continue
            at, ok = rec
            if not ok:
                findings.append(f"{leg}/{store}: last restore verification FAILED")
            elif now - at > QUARTER_SECONDS:
                findings.append(
                    f"{leg}/{store}: restore verification overdue "
                    f"({(now - at) // WEEK_SECONDS}w > 13w)"
                )
    return findings


def _self_check() -> None:
    legs = ["fleet-queue", "general", "id"]
    slots = rotation(legs)
    assert len(slots) == 9
    assert {(s.leg, s.store) for s in slots} == {(l, st) for l in legs for st in STORES}
    assert due_slot(legs, 0) == due_slot(legs, 9)  # cycle wraps
    led = Ledger()
    now = 100 * WEEK_SECONDS
    for leg in legs:
        for store in STORES:
            led.record(leg, store, at=now - WEEK_SECONDS, ok=True)
    assert watchdog_findings(led, legs, now=now) == []
    led.record("id", "drive", at=now - WEEK_SECONDS, ok=False)
    assert any("id/drive" in f for f in watchdog_findings(led, legs, now=now))
    print("restore_verification_rotation self-check ok")


if __name__ == "__main__":
    _self_check()
