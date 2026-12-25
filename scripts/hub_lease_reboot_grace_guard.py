#!/usr/bin/env python3
"""Guard for #22860: NFSv4-style reboot grace for leased capability
reclamation in ID hubs. After a hub restart, existing clients get one
bounded grace window (at most one lease interval) to reclaim active
writer/world leases before new conflicting grants are issued."""
from __future__ import annotations


def check_hub(state: dict) -> list[str]:
    findings: list[str] = []
    interval = state.get("lease_interval_s")
    grace = state.get("grace_s")
    reboot_at = state.get("reboot_at")
    if not isinstance(interval, (int, float)) or interval <= 0:
        findings.append("lease interval missing or non-positive")
        interval = None
    if not isinstance(grace, (int, float)) or grace <= 0:
        findings.append("reboot grace period missing or unbounded")
        grace = None
    elif interval is not None and grace > interval:
        findings.append("grace period exceeds one lease interval")
    if reboot_at is None:
        findings.append("reboot time unknown; grace window cannot be proven")
    seen: set = set()
    for grant in state.get("grants", []):
        gid = grant.get("id")
        if gid in seen:
            findings.append(f"duplicate grant id {gid!r}")
        seen.add(gid)
        at = grant.get("at")
        kind = grant.get("kind")
        if at is None or reboot_at is None or grace is None:
            findings.append(f"grant {gid!r} timing unknown")
            continue
        in_grace = reboot_at <= at < reboot_at + grace
        if kind == "new_conflicting" and in_grace:
            findings.append(
                f"new conflicting grant {gid!r} issued during reboot grace")
        if kind == "reclaim" and not grant.get("prior_lease"):
            findings.append(f"reclaim {gid!r} without a prior lease")
        if kind == "reclaim" and at >= reboot_at + grace:
            findings.append(f"reclaim {gid!r} after grace expiry")
        if kind not in ("reclaim", "new_conflicting", "new_nonconflicting"):
            findings.append(f"grant {gid!r} has unknown kind {kind!r}")
    return findings


def _self_check() -> None:
    good = {"lease_interval_s": 30, "grace_s": 30, "reboot_at": 1000,
            "grants": [{"id": "a", "kind": "reclaim", "at": 1010,
                        "prior_lease": True},
                       {"id": "b", "kind": "new_conflicting", "at": 1040}]}
    assert check_hub(good) == [], check_hub(good)
    bad = dict(good, grants=[{"id": "c", "kind": "new_conflicting",
                              "at": 1005}])
    assert check_hub(bad), "conflicting grant in grace must be flagged"


if __name__ == "__main__":
    _self_check()
    print("hub_lease_reboot_grace_guard self-check ok")
