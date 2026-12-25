#!/usr/bin/env python3
"""spaces_plan_parity_guard (#9853). Muse Spaces plan parity: selectable baselines, derived columns, sortable tables, dominance filters, provider selection, Carbon completeness, one data load. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class SpacesPlanParityGuardSlice:
    name: str
    selectable_baselines: bool = False
    derived_columns: bool = False
    sortable_columns: bool = False
    dominance_filters: bool = False
    provider_selection: bool = False
    carbon_parity: bool = False
    one_data_load: bool = False
    parity_acceptance: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.selectable_baselines:
            f.append(f"{t.name}: multiple selectable baselines present")
        if not t.derived_columns:
            f.append(
                f"{t.name}: score-vs-cost and score-vs-speed derived columns present"
            )
        if not t.sortable_columns:
            f.append(f"{t.name}: every table column sortable")
        if not t.dominance_filters:
            f.append(
                f"{t.name}: hide slower/dumber/more-expensive and hide-dominated filters present"
            )
        if not t.provider_selection:
            f.append(
                f"{t.name}: provider-level selection/filtering present, not model-level only"
            )
        if not t.carbon_parity:
            f.append(
                f"{t.name}: Carbon present with measured/guess flags matching plan views"
            )
        if not t.one_data_load:
            f.append(
                f"{t.name}: Spaces and plan views share one data load from the database"
            )
        if not t.parity_acceptance:
            f.append(
                f"{t.name}: each parity feature demonstrably works on the same underlying data"
            )
    return f


def _sound():
    return SpacesPlanParityGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([SpacesPlanParityGuardSlice("s2")])
    print("spaces_plan_parity_guard self-check OK")


if __name__ == "__main__":
    _self_check()
