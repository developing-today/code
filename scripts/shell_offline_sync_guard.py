#!/usr/bin/env python3
"""Guard for #6279 (more shells): offline/sync policy slice.

Distinct from lane KL's shell_capability_conformance: this checks the
Phase-14 principles in operation — hosted is a backstop, never a
requirement; offline work is durable; sync conflicts surface instead of
silently overwriting; capability degradation is declared, not hidden.
"""

import sys

CONFLICT_POLICIES = {"surface", "merge", "keep-both"}


def validate(record):
    findings = []
    if not record.get("shell"):
        findings.append("shell not named")
    if record.get("hosted_required"):
        findings.append("hosted service is required; it must be a backstop")
    if not record.get("self_host_usable"):
        findings.append("not completely usable self-hosted")
    queued = record.get("queued_ops") or 0
    if queued and not record.get("offline_queue_durable"):
        findings.append(f"{queued} queued offline ops are not durable")
    if record.get("offline_writes") and not record.get("offline_queue_durable"):
        findings.append("offline writes without a durable queue")
    policy = record.get("sync_conflict_policy")
    if policy not in CONFLICT_POLICIES:
        findings.append(
            f"sync conflict policy {policy!r} silently overwrites or is undeclared"
        )
    if record.get("capabilities_missing") and not record.get("degradation_declared"):
        findings.append("missing capabilities are not declared to the user")
    if not record.get("direct_peer_transfer"):
        findings.append("no direct peer transfer path; hosted relay is forced")
    if record.get("sync_state") == "synced" and queued:
        findings.append("reports synced while offline ops are still queued")
    return findings


def _self_check():
    good = {
        "shell": "mobile",
        "hosted_required": False,
        "self_host_usable": True,
        "queued_ops": 3,
        "offline_queue_durable": True,
        "offline_writes": True,
        "sync_conflict_policy": "surface",
        "capabilities_missing": ["hardware-keys"],
        "degradation_declared": True,
        "direct_peer_transfer": True,
        "sync_state": "pending",
    }
    assert validate(good) == [], validate(good)
    assert validate(dict(good, hosted_required=True))
    print("shell_offline_sync_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
