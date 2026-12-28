#!/usr/bin/env python3
"""Federation peer trust classes / replication entitlement / replica CLI guard (#22867).

Bounded slice: pure validation core for the named invariants.
Live/host wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Record:
    name: str
    trust_class_declared: bool = True
    entitlement_checked: bool = True
    inventory_bounded: bool = True
    operator_cli: bool = True
    untrusted_peer_refused: bool = True
    trust_downgrade_named: bool = True
    replica_phase_gated: bool = True
    implicit_full_trust: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.trust_class_declared:
            f.append(f"{p} federation peer trust class not declared")
        if not it.entitlement_checked:
            f.append(f"{p} replication inventory entitlement not checked")
        if not it.inventory_bounded:
            f.append(f"{p} replication inventory unbounded")
        if not it.operator_cli:
            f.append(f"{p} replica phase 5 operator CLI missing")
        if not it.untrusted_peer_refused:
            f.append(f"{p} untrusted peer not refused replication")
        if not it.trust_downgrade_named:
            f.append(f"{p} peer trust downgrade not named/audited")
        if not it.replica_phase_gated:
            f.append(f"{p} replica phase advance not gated on evidence")
        if it.implicit_full_trust:
            f.append(f"{p} peer implicitly fully trusted")
    return f


def _self_check():
    assert validate([Record("a")]) == []
    assert validate([Record("a", trust_class_declared=False)])
    assert validate([Record("a", implicit_full_trust=True)])
    print("federation_peer_trust_guard self-check OK")


if __name__ == "__main__":
    _self_check()
