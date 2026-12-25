#!/usr/bin/env python3
"""Provider model inventory diff guard (#1241).

Provider model-list warnings must reflect the real inventory: a
model that vanished without a warning, an empty inventory
presented as healthy, a diff naming an unknown provider, duplicate
model ids, or a stale inventory presented as fresh are findings —
the gap between the model list and usage stays visible instead of
silent. Pure core; live providers stay with the umbrella.
"""
from __future__ import annotations
from dataclasses import dataclass, field

MAX_INVENTORY_AGE_S = 3600


@dataclass(frozen=True)
class Inventory:
    provider: str
    models: tuple = ("model-a", "model-b")
    previous_models: tuple = ("model-a", "model-b")
    vanished_warned: bool = True
    presented_healthy: bool = True
    known_provider: bool = True
    age_s: int = 60
    presented_fresh: bool = True


def validate(items) -> list:
    f = []
    for inv in items:
        p = f"{inv.provider}:"
        vanished = set(inv.previous_models) - set(inv.models)
        if vanished and not inv.vanished_warned:
            f.append(f"{p} models vanished without warning "
                     f"{sorted(vanished)}")
        if not inv.models and inv.presented_healthy:
            f.append(f"{p} empty model inventory presented as healthy")
        if not inv.known_provider:
            f.append(f"{p} inventory diff for unknown provider")
        if len(set(inv.models)) != len(inv.models):
            f.append(f"{p} duplicate model ids in inventory")
        if inv.age_s > MAX_INVENTORY_AGE_S and inv.presented_fresh:
            f.append(f"{p} stale model inventory ({inv.age_s}s) "
                     f"presented as fresh")
        if inv.age_s < 0:
            f.append(f"{p} inventory age cannot be negative")
    return f


def _sound():
    return Inventory("provider-x")


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Inventory("provider-x", (), ("model-a",), False,
                               True, False, 99999, True)])
    print("provider_model_inventory_diff_guard self-check OK")


if __name__ == "__main__":
    _self_check()
