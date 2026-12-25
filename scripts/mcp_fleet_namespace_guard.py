#!/usr/bin/env python3
"""Fleet MCP through mcpx namespace guard (#10393).

Convergence rule: fleet's MCP runs through mcpx, never a fourth
copy of the connect machinery. Fleet registers namespaced `fleet`
(or `fleet.<hostname>[.n]` on collision), its conventional endpoint
forwards to mcpx, remotes carry their own auth/secrets, fan-out
helpers cover map/collect/any/first, and results keep depth+path
metadata. Pure core; live wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

FANOUT = ("map", "collect", "any", "first")


@dataclass(frozen=True)
class FleetMcp:
    name: str
    via_mcpx: bool = True
    fourth_copy: bool = False
    namespace: str = "fleet"
    collision: bool = False
    forwards_to_mcpx: bool = True
    remote_auth_managed: bool = True
    fanout_modes: tuple = FANOUT
    result_metadata: bool = True
    promotion_checked: bool = True


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.via_mcpx:
            f.append(f"{p} fleet MCP not run through mcpx")
        if it.fourth_copy:
            f.append(f"{p} fourth copy of connect machinery built")
        if it.namespace != "fleet" and not it.namespace.startswith("fleet."):
            f.append(f"{p} namespace {it.namespace!r} not fleet-rooted")
        if it.collision and it.namespace == "fleet":
            f.append(f"{p} namespace collision without hostname suffix")
        if not it.forwards_to_mcpx:
            f.append(f"{p} conventional endpoint does not forward to mcpx")
        if not it.remote_auth_managed:
            f.append(f"{p} remote auth/secrets not managed by connection")
        for mode in FANOUT:
            if mode not in it.fanout_modes:
                f.append(f"{p} fan-out mode {mode} missing")
        if not it.result_metadata:
            f.append(f"{p} result depth/path metadata not preserved")
        if not it.promotion_checked:
            f.append(f"{p} secondary promotion not permission-checked")
    return f


def _self_check():
    assert validate([FleetMcp("a")]) == []
    assert validate([FleetMcp("a", fourth_copy=True)])
    assert validate([FleetMcp("a", collision=True)])
    assert validate([FleetMcp("a", fanout_modes=("map",))])
    print("mcp_fleet_namespace_guard self-check OK")


if __name__ == "__main__":
    _self_check()
