#!/usr/bin/env python3
"""WASI 0.2 WIT world + epoch/fuel budgets for ID guests (#22853).

Bounded policy core: untrusted guest components import only the
baseline WIT world (virtual clock, deterministic PRNG, scoped
storage handles) and run under explicit Wasmtime epoch/fuel and
ResourceLimiter quotas; ambient authority imports are refused.
"""

from __future__ import annotations

import sys

BASELINE_IMPORTS = frozenset(
    {
        "id:guest/virtual-clock",
        "id:guest/deterministic-prng",
        "id:guest/scoped-storage",
    }
)
AMBIENT_IMPORTS = frozenset(
    {
        "wasi:filesystem",
        "wasi:sockets",
        "wasi:environment",
        "wasi:clocks/wall-clock",
        "wasi:random",
    }
)
MAX_FUEL = 10**10
MAX_EPOCH_DEADLINE_TICKS = 10_000
MAX_MEMORY_BYTES = 256 * 1024 * 1024


def world_findings(world: dict) -> list[str]:
    findings: list[str] = []
    imports = world.get("imports", [])
    for name in imports:
        root = name.split("@")[0]
        if any(root == a or root.startswith(a + "/") for a in AMBIENT_IMPORTS):
            findings.append(f"ambient import {name!r} refused for untrusted guests")
        elif root not in BASELINE_IMPORTS:
            findings.append(f"import {name!r} outside baseline WIT world")
    missing = sorted(BASELINE_IMPORTS - {i.split("@")[0] for i in imports})
    if world.get("requires_baseline") and missing:
        findings.append(f"baseline imports missing: {', '.join(missing)}")
    if world.get("storage_scope") in (None, "", "*"):
        findings.append("scoped-storage handle without a named scope refused")
    if world.get("prng_seed_source") not in (None, "host-deterministic"):
        findings.append(
            "guest PRNG must be host-seeded deterministic, "
            f"got {world.get('prng_seed_source')!r}"
        )
    return findings


def budget_findings(budget: dict) -> list[str]:
    findings: list[str] = []
    fuel = budget.get("fuel")
    if not isinstance(fuel, int) or fuel <= 0:
        findings.append("fuel budget must be a positive integer (unbounded refused)")
    elif fuel > MAX_FUEL:
        findings.append(f"fuel {fuel} exceeds ceiling {MAX_FUEL}")
    epoch = budget.get("epoch_deadline_ticks")
    if not isinstance(epoch, int) or epoch <= 0:
        findings.append("epoch deadline must be set (preemption required)")
    elif epoch > MAX_EPOCH_DEADLINE_TICKS:
        findings.append(
            f"epoch deadline {epoch} exceeds ceiling {MAX_EPOCH_DEADLINE_TICKS}"
        )
    memory = budget.get("memory_bytes")
    if not isinstance(memory, int) or memory <= 0:
        findings.append("ResourceLimiter memory quota must be set")
    elif memory > MAX_MEMORY_BYTES:
        findings.append(f"memory quota {memory} exceeds ceiling {MAX_MEMORY_BYTES}")
    for field in ("table_elements", "instances", "tables"):
        value = budget.get(field)
        if not isinstance(value, int) or value <= 0:
            findings.append(f"ResourceLimiter {field} quota must be set")
    if budget.get("fuel_refill_on_yield"):
        findings.append("fuel refill on yield defeats the budget; refused")
    return findings


def _self_check() -> int:
    world = {
        "imports": sorted(BASELINE_IMPORTS),
        "storage_scope": "app-data",
        "prng_seed_source": "host-deterministic",
        "requires_baseline": True,
    }
    assert world_findings(world) == []
    budget = {
        "fuel": 10**8,
        "epoch_deadline_ticks": 100,
        "memory_bytes": 64 * 1024 * 1024,
        "table_elements": 1024,
        "instances": 4,
        "tables": 4,
    }
    assert budget_findings(budget) == []
    print("wasi_guest_budget_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
