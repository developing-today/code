#!/usr/bin/env python3
"""pm-dispatch origin-socket watchdog policy (code#17145).

A dead origin socket 502s the public path while the service and the
tunnel edge both look healthy. Pure policy core: callers supply the
four probe results and the port wiring; this names the layer and
the repair, and flags the 4801/4879-style port split.
"""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Probes:
    tunnel_edge_ready: bool
    service_healthy: bool      # local /health on the service port
    socket_active: bool        # origin socket unit state
    public_ok: bool            # public path end-to-end


def diagnose(p: Probes) -> tuple[str, str]:
    """Return (layer, action)."""
    if p.public_ok:
        if not p.socket_active:
            return ("origin-socket",
                    "public ok only via fallback; restart socket unit")
        return ("none", "healthy")
    if not p.tunnel_edge_ready:
        return ("tunnel-edge", "restart/repair tunnel connector")
    if not p.service_healthy:
        return ("service", "restart service; socket alone cannot fix")
    if not p.socket_active:
        # The #17145 shape: edge ready, service healthy, socket dead.
        return ("origin-socket",
                "restart socket unit (not the healthy service); "
                "public 502 is the dead origin")
    return ("unknown",
            "edge, service, socket all report ok but public fails; "
            "page with probe transcript, do not restart blindly")


def port_split(ingress_ports: set[int], listener_ports: set[int],
               interim_bridge: bool) -> list[str]:
    """Ingress rules must target a declared listener. An interim
    bridge is a finding even when traffic flows through it."""
    findings = [f"ingress port {port} has no declared listener"
                for port in sorted(ingress_ports - listener_ports)]
    if interim_bridge:
        findings.append("interim bridge unit present; declare the "
                        "listener in the flake or move ingress, "
                        "then remove the bridge")
    return findings


def _self_check() -> None:
    dead = Probes(True, True, False, False)
    assert diagnose(dead)[0] == "origin-socket"
    assert port_split({4801}, {4879}, True)
    assert port_split({4879}, {4879}, False) == []
    print("origin_socket_watchdog self-check ok")


if __name__ == "__main__":
    _self_check()
