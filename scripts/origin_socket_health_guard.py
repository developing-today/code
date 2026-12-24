#!/usr/bin/env python3
"""Origin-socket health policy core (#17145).

Bounded slice: pm-dispatch's public 502 came from a failed origin socket
unit while the service itself was locally healthy and tunnel connectors
were ready. Socket state, service state, and tunnel state are three
distinct signals; health is the conjunction, and a watchdog that checks
only the tunnel edge cannot see a dead origin socket. Live wiring open.
"""
from __future__ import annotations

import sys

DECLARED_PORTS = {4801, 4879}


def validate_origin_health(report: dict) -> list[str]:
    findings: list[str] = []
    socket_ok = report.get("socket_unit_active") is True
    service_ok = report.get("service_local_health_ok") is True
    tunnel_ok = report.get("tunnel_connectors_ready") is True
    if report.get("reported_healthy") and not (socket_ok and service_ok
                                                and tunnel_ok):
        findings.append("healthy requires socket + service + tunnel all ok")
    if service_ok and not socket_ok and not report.get("socket_failure_named"):
        findings.append("dead origin socket with healthy service must be named")
    if not report.get("watchdog_checks_socket_unit"):
        findings.append("watchdog must check the origin socket unit itself")
    if not report.get("socket_auto_restart_or_alert"):
        findings.append("socket failure needs auto-restart or an alert")
    ports = report.get("declared_ports")
    if not isinstance(ports, (list, set)) or set(ports) != DECLARED_PORTS:
        findings.append("4801/4879 port split must be declared exactly")
    if report.get("public_502_without_origin_check"):
        findings.append("public 502 triage must check the origin socket first")
    if report.get("failure_cause_unrecorded"):
        findings.append("socket failure cause must be recorded from journal")
    return findings


def _self_check() -> int:
    rep = {"socket_unit_active": True, "service_local_health_ok": True,
           "tunnel_connectors_ready": True, "reported_healthy": True,
           "watchdog_checks_socket_unit": True,
           "socket_auto_restart_or_alert": True,
           "declared_ports": [4801, 4879]}
    assert validate_origin_health(rep) == []
    dead = dict(rep, socket_unit_active=False)
    assert validate_origin_health(dead)
    print("origin_socket_health_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
