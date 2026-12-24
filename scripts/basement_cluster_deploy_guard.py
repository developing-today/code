#!/usr/bin/env python3
"""Basement-cluster deployment-pack policy core (#10697).

Single-node host pack: one public main endpoint, deeper
backend pieces behind private tunnels with limited trusted
access only.  Asleep worlds cost no CPU (power/thermal is the
ceiling), power events are ordinary host restarts, a world is
added by copying its directory in while asleep, and capacity
is read from the per-state census.
"""

from __future__ import annotations

WORLD_STATES = ("awake", "asleep")


def audit(pack: dict) -> list:
    findings = []
    if pack.get("public_endpoints") != 1:
        findings.append("exactly one public main endpoint")
    for backend in pack.get("backends", []):
        if backend.get("reach") != "private-tunnel":
            findings.append(
                f"backend {backend.get('name')} must be private-tunnel only"
            )
    if not pack.get("data_root"):
        findings.append("data-root layout declared")
    if not pack.get("restart_recovery"):
        findings.append("power-event restart recovery declared")
    if not pack.get("operator_cli"):
        findings.append("operator CLI answers from the pack alone")
    return findings


def may_add_world(*, world_state: str) -> tuple:
    if world_state not in WORLD_STATES:
        return False, "unknown world state"
    if world_state != "asleep":
        return False, "copy a world in while asleep"
    return True, "copy directory in, then wake"


def capacity(census: dict, *, awake_ceiling: int) -> tuple:
    awake = census.get("awake", 0)
    asleep = census.get("asleep", 0)
    if awake > awake_ceiling:
        return False, f"awake {awake} over thermal ceiling {awake_ceiling}"
    return True, f"awake {awake}/{awake_ceiling}, asleep {asleep} (no CPU)"


def _self_check() -> None:
    good = {
        "public_endpoints": 1,
        "data_root": "/srv/id",
        "restart_recovery": True,
        "operator_cli": True,
        "backends": [{"name": "iroh", "reach": "private-tunnel"}],
    }
    assert audit(good) == []
    assert audit(dict(good, public_endpoints=2))
    assert may_add_world(world_state="asleep")[0]
    assert not capacity({"awake": 9}, awake_ceiling=4)[0]
    print("basement_cluster_deploy_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
