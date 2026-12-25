#!/usr/bin/env python3
"""world_month_cost_basis_guard (#19977). World-month cost slice: named deployment/period/region/host, provisioned+active both reported, categories separated, measured vs estimate never conflated. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class WorldMonthCostBasisGuardSlice:
    name: str
    deployment_named: bool = False
    provisioned_and_active: bool = False
    idle_visible: bool = False
    categories_separated: bool = False
    sources_cited: bool = False
    estimate_not_measured: bool = False
    unit_and_currency: bool = False
    period_complete: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.deployment_named:
            f.append(f"{t.name}: deployment, period, region, host class must be named")
        if not t.provisioned_and_active:
            f.append(f"{t.name}: both provisioned- and active-world-month required")
        if not t.idle_visible:
            f.append(f"{t.name}: idle capacity/utilization must remain visible")
        if not t.categories_separated:
            f.append(f"{t.name}: compute/storage/egress/shared must be separated")
        if not t.sources_cited:
            f.append(f"{t.name}: provider billing/usage sources must be cited")
        if not t.estimate_not_measured:
            f.append(f"{t.name}: estimates must not be presented as measured")
        if not t.unit_and_currency:
            f.append(f"{t.name}: unit and currency must be stated")
        if not t.period_complete:
            f.append(
                f"{t.name}: period must be complete, not partial presented as month"
            )
    return f


def _sound():
    return WorldMonthCostBasisGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([WorldMonthCostBasisGuardSlice("s2")])
    print("world_month_cost_basis_guard self-check OK")


if __name__ == "__main__":
    _self_check()
