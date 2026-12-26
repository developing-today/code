#!/usr/bin/env python3
"""Hub tier-limit guard (#15056).

The 10x stress tier (10,000 idle / 1,000 active worlds) is
unreachable while world_bench builds its hub with
HubLimits::default() (max_open_worlds=256): eviction only
frees unleased durable worlds, so concurrent leases cap at
256.  Bench hubs must take tier-sized limits; the production
default and its eviction behaviour stay deliberate (#557).
Pure decision core; the bench re-run stays with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass

PRODUCTION_DEFAULT_MAX_OPEN = 256
TIERS = {"1x": (1000, 100), "10x": (10000, 1000)}


@dataclass(frozen=True)
class BenchHub:
    hub_id: str
    tier: str = "10x"
    max_open_worlds: int = 1000
    idle_worlds: int = 10000
    active_leases: int = 1000
    uses_production_default: bool = False
    eviction_enabled: bool = True
    evicts_leased_worlds: bool = False
    limits_recorded_in_run: bool = True


def validate(hubs) -> list:
    findings = []
    for h in hubs:
        if h.tier not in TIERS:
            findings.append(f"{h.hub_id}: unknown stress tier {h.tier!r}")
            continue
        idle, active = TIERS[h.tier]
        if h.uses_production_default:
            findings.append(
                f"{h.hub_id}: bench hub must not use "
                f"HubLimits::default() (max_open_worlds="
                f"{PRODUCTION_DEFAULT_MAX_OPEN}); tier-sized "
                f"limits required"
            )
        if h.max_open_worlds < active:
            findings.append(
                f"{h.hub_id}: max_open_worlds {h.max_open_worlds} "
                f"below {h.tier} active leases {active}; tier "
                f"unreachable (eviction frees only unleased worlds)"
            )
        if h.active_leases > active:
            findings.append(
                f"{h.hub_id}: active leases {h.active_leases} "
                f"exceed {h.tier} tier size {active}"
            )
        if h.idle_worlds > idle:
            findings.append(
                f"{h.hub_id}: idle worlds {h.idle_worlds} exceed "
                f"{h.tier} tier size {idle}"
            )
        if not h.eviction_enabled:
            findings.append(
                f"{h.hub_id}: raising the cap must not remove "
                f"eviction (#557 memory budgets)"
            )
        if h.evicts_leased_worlds:
            findings.append(
                f"{h.hub_id}: eviction frees unleased durable "
                f"worlds only, never leased worlds"
            )
        if not h.limits_recorded_in_run:
            findings.append(
                f"{h.hub_id}: hub limits must be recorded in the bench run record"
            )
    return findings


def _self_check() -> None:
    assert validate([BenchHub("h1")]) == []
    assert validate([BenchHub("h2", uses_production_default=True, max_open_worlds=256)])
    print("hub_tier_limit_guard self-check ok")


if __name__ == "__main__":
    _self_check()
