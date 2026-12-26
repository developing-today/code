#!/usr/bin/env python3
"""Provider registry and declaration lifecycle (IDEA-0004) guard (#22048).

Bounded slice: pure validation core for the named invariants.
Live/host wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Record:
    name: str
    lifecycle_states: bool = True
    signed_manifest: bool = True
    grant_bound: bool = True
    tombstone_retained: bool = True
    stale_marked: bool = True
    supersede_named: bool = True
    inventory_updated: bool = True
    live_without_admission: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.lifecycle_states:
            f.append(
                f"{p} provider lifecycle states incomplete (filed/admitted/live/suspended/superseded/stale/tombstoned)"
            )
        if not it.signed_manifest:
            f.append(f"{p} provider manifest not signed")
        if not it.grant_bound:
            f.append(f"{p} provider admission not bound to a grant")
        if not it.tombstone_retained:
            f.append(f"{p} tombstoned provider record not retained")
        if not it.stale_marked:
            f.append(f"{p} stale provider not marked stale")
        if not it.supersede_named:
            f.append(f"{p} superseded provider successor not named")
        if not it.inventory_updated:
            f.append(f"{p} idea inventory not updated with provider state")
        if it.live_without_admission:
            f.append(f"{p} provider live without admission")
    return f


def _self_check():
    assert validate([Record("a")]) == []
    assert validate([Record("a", lifecycle_states=False)])
    assert validate([Record("a", live_without_admission=True)])
    print("provider_registry_lifecycle_guard self-check OK")


if __name__ == "__main__":
    _self_check()
