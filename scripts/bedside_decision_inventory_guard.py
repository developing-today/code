#!/usr/bin/env python3
"""Bedside decision/inventory guard (#9369, BA-W05).

Unknown ratings never become zero silently; bits/bytes and
currencies/units cannot be conflated; ambiguous text or
receipt matching cannot mutate inventory without review;
allocation totals reconcile without tag double-counting;
concurrent stock changes conflict safely instead of
overwriting.  Pure decision core; live wiring stays with
the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

UNIT_FAMILIES = {
    "bit": "data", "byte": "data",
    "USD": "currency", "EUR": "currency", "GBP": "currency",
    "g": "mass", "kg": "mass", "ml": "volume", "l": "volume",
}


@dataclass(frozen=True)
class Rating:
    person: str
    value: object = None        # None = unknown, never zero
    weight: float = 1.0


@dataclass(frozen=True)
class Quantity:
    amount: float
    unit: str


@dataclass(frozen=True)
class ReceiptMatch:
    match_id: str
    ambiguous: bool = False
    reviewed: bool = False
    mutates_inventory: bool = False


@dataclass(frozen=True)
class Allocation:
    tag: str
    amount: float


def compare_ratings(ratings) -> list:
    findings = []
    for r in ratings:
        if r.value is None:
            findings.append(
                f"{r.person}: unknown rating must stay "
                f"unknown, never zero")
        if r.weight <= 0:
            findings.append(
                f"{r.person}: weight must be explicit and "
                f"positive")
    return findings


def add_quantities(a: Quantity, b: Quantity):
    """Returns (total, findings); conflated units refuse."""
    fa, fb = UNIT_FAMILIES.get(a.unit), UNIT_FAMILIES.get(b.unit)
    if fa is None or fb is None:
        return None, [f"unknown unit in {a.unit!r}/{b.unit!r}"]
    if a.unit != b.unit:
        return None, [
            f"units {a.unit} and {b.unit} cannot be conflated; "
            f"convert explicitly first"]
    return Quantity(a.amount + b.amount, a.unit), []


def validate_receipts(matches) -> list:
    findings = []
    for m in matches:
        if m.ambiguous and m.mutates_inventory \
                and not m.reviewed:
            findings.append(
                f"{m.match_id}: ambiguous receipt match "
                f"cannot mutate inventory without review")
    return findings


def reconcile_allocations(total: float, allocations) -> list:
    findings = []
    seen = set()
    for a in allocations:
        if a.tag in seen:
            findings.append(
                f"tag {a.tag} allocated twice "
                f"(double-counting)")
        seen.add(a.tag)
    summed = round(sum(a.amount for a in allocations), 2)
    if summed != round(total, 2):
        findings.append(
            f"allocations sum {summed} != total "
            f"{round(total, 2)}; totals must reconcile")
    return findings


def stock_update(current_version: int, base_version: int):
    """Concurrent change conflicts; never silent overwrite."""
    if base_version != current_version:
        return False, (
            f"stock changed concurrently (base "
            f"{base_version} != current {current_version}); "
            f"conflict, re-read before writing")
    return True, ""


def _self_check() -> None:
    assert compare_ratings([Rating("a", 4)]) == []
    assert compare_ratings([Rating("a", None)])
    total, findings = add_quantities(Quantity(1, "byte"),
                                     Quantity(8, "bit"))
    assert total is None and findings
    assert reconcile_allocations(
        10.0, [Allocation("food", 6.0),
               Allocation("home", 4.0)]) == []
    assert stock_update(3, 2)[0] is False
    print("bedside_decision_inventory_guard self-check OK")


if __name__ == "__main__":
    _self_check()
