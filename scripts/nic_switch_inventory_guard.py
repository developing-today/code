#!/usr/bin/env python3
"""Guard for NIC / switch-gear inventory evidence (code#1097).

The dictated 'at least 200 Gb ports' claim is not evidence: the exact
NIC model and negotiated link speed on a core machine, plus the switch
inventory between core machines, must be recorded in the inventory and
doc/inventory/routing-and-switching.md. Any gap (missing switch, slower
links than the replication design assumes) is filed as its own issue.
"""

from __future__ import annotations


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("dictated_claim_as_evidence"):
        findings.append("dictated port claim treated as evidence")
    machines = record.get("core_machines") or []
    if not machines:
        findings.append("no core machine NIC reading recorded")
    for machine in machines:
        if not machine.get("nic_model"):
            findings.append(f"{machine.get('name', '?')}: NIC model not recorded")
        speed = machine.get("negotiated_gbps")
        if not isinstance(speed, (int, float)) or speed <= 0:
            findings.append(
                f"{machine.get('name', '?')}: negotiated link speed not measured"
            )
    if record.get("switch_inventory_recorded") is not True:
        findings.append("switch inventory between core machines not recorded")
    if record.get("inventory_updated") is not True:
        findings.append("inventory not updated with NIC/switch facts")
    if record.get("routing_doc_updated") is not True:
        findings.append("doc/inventory/routing-and-switching.md not updated")
    assumed = record.get("replication_assumed_gbps")
    measured = [
        m["negotiated_gbps"]
        for m in machines
        if isinstance(m.get("negotiated_gbps"), (int, float))
    ]
    gap = bool(record.get("switch_missing")) or (
        isinstance(assumed, (int, float)) and measured and min(measured) < assumed
    )
    if gap and not record.get("gap_issue_filed"):
        findings.append(
            "gap (missing switch / slower links) not filed as its own issue"
        )
    if record.get("claimed_complete") and findings:
        findings.append("claimed complete with inventory evidence incomplete")
    return findings


def _self_check() -> None:
    good = {
        "core_machines": [
            {"name": "core-1", "nic_model": "CX7", "negotiated_gbps": 200}
        ],
        "switch_inventory_recorded": True,
        "inventory_updated": True,
        "routing_doc_updated": True,
        "replication_assumed_gbps": 100,
        "claimed_complete": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("nic_switch_inventory_guard self-check OK")


if __name__ == "__main__":
    _self_check()
