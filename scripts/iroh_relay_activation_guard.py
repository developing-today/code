#!/usr/bin/env python3
"""Iroh relay/discovery activation guard (#14719).

Self-hosted iroh-relay and pkarr/iroh-dns-server run under
our own zones from day one; NodeIds are bound to fleet
identities in the registry and issued/rotated under host-key
custody, so decommissioning a host is one revocation.  The
configs landed loopback-only with placeholder DNS origins —
activation is the remaining step, and it must not silently
ship placeholders: a relay or discovery endpoint counts as
activated only when it is reachable on a real fleet zone,
the pilot defaults to it, and every NodeId it serves is
registry-bound.  Pure decision core; host activation stays
with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

PLACEHOLDER_MARKERS = ("example.", "placeholder", "localhost",
                       "127.0.0.1", "[::1]")


@dataclass(frozen=True)
class Endpoint:
    kind: str                   # "relay" | "discovery"
    origin: str                 # public origin / zone name
    loopback_only: bool = False
    reachable: bool = False


@dataclass(frozen=True)
class Activation:
    endpoints: tuple            # Endpoint set
    fleet_zones: tuple          # zones we own
    pilot_defaults_to_self_hosted: bool = False
    node_ids_registry_bound: bool = False
    decommission_revokes_node_id: bool = False


def _is_placeholder(origin: str) -> bool:
    return any(m in origin for m in PLACEHOLDER_MARKERS)


def validate_activation(act: Activation) -> list:
    findings = []
    kinds = {e.kind for e in act.endpoints}
    for kind in ("relay", "discovery"):
        if kind not in kinds:
            findings.append(f"no {kind} endpoint declared")
    for e in act.endpoints:
        if e.kind not in ("relay", "discovery"):
            findings.append(f"unknown endpoint kind: {e.kind}")
            continue
        if _is_placeholder(e.origin):
            findings.append(
                f"{e.kind} origin {e.origin} is a placeholder; "
                f"activation refused")
        elif not any(e.origin == z or e.origin.endswith("." + z)
                     for z in act.fleet_zones):
            findings.append(
                f"{e.kind} origin {e.origin} is not under a "
                f"fleet zone")
        if e.loopback_only:
            findings.append(
                f"{e.kind} is loopback-only; not activated")
        if not e.reachable:
            findings.append(f"{e.kind} not reachable")
    if not act.pilot_defaults_to_self_hosted:
        findings.append("pilot does not default to self-hosted relay")
    if not act.node_ids_registry_bound:
        findings.append("NodeIds not bound to registry identities")
    if not act.decommission_revokes_node_id:
        findings.append(
            "decommissioning a host must revoke its NodeId "
            "(one revocation)")
    return findings


def activated(act: Activation) -> tuple:
    """(bool, reason).  Activated only with zero findings —
    placeholders and loopback configs never count."""
    findings = validate_activation(act)
    if findings:
        return False, findings[0]
    return True, "relay + discovery live under fleet zones"


def _self_check() -> None:
    good = Activation(
        endpoints=(
            Endpoint("relay", "relay.fleet.internal",
                     reachable=True),
            Endpoint("discovery", "dns.fleet.internal",
                     reachable=True),
        ),
        fleet_zones=("fleet.internal",),
        pilot_defaults_to_self_hosted=True,
        node_ids_registry_bound=True,
        decommission_revokes_node_id=True)
    assert activated(good)[0]
    bad = Activation(
        endpoints=(Endpoint("relay", "127.0.0.1:3340",
                            loopback_only=True),),
        fleet_zones=("fleet.internal",))
    assert not activated(bad)[0]
    print("iroh_relay_activation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
