#!/usr/bin/env python3
"""PostgreSQL amcheck ShareLock guard (#25577).

bt_index_parent_check / pg_amcheck --parent-check take ShareLock, which
blocks concurrent DML: never run them against a primary write node
outside a maintenance window. Online primary checks use
bt_index_check(..., heapallindexed := true). After an OS upgrade,
standby collation verification is required.
"""

import re
import sys

PARENT_RE = re.compile(
    r"bt_index_parent_check|--parent-check\b|parent_check\s*=\s*true", re.I
)
HEAPALL_RE = re.compile(
    r"bt_index_check\s*\([^)]*heapallindexed\s*:?=\s*true", re.I | re.S
)


def audit(plan):
    findings = []
    if not isinstance(plan, dict):
        return ["plan: not a mapping"]
    role = str(plan.get("target_role") or "").lower()
    if role not in ("primary", "standby", "replica"):
        findings.append(f"target_role: {role or 'missing'} unknown, never assumed safe")
    commands = plan.get("commands") or []
    if not commands:
        findings.append("commands: none supplied, amcheck plan unverified")
    text = "\n".join(str(c) for c in commands)
    parent = bool(PARENT_RE.search(text))
    if parent and role == "primary" and not plan.get("maintenance_window"):
        findings.append(
            "parent-check on primary without maintenance window: ShareLock "
            "blocks concurrent DML"
        )
    if (
        parent
        and role == "primary"
        and plan.get("maintenance_window")
        and not plan.get("dml_quiesced")
    ):
        findings.append(
            "parent-check on primary in window but DML not quiesced: "
            "ShareLock will queue/block writers"
        )
    if role == "primary" and "bt_index_check" in text and not HEAPALL_RE.search(text):
        findings.append(
            "online primary bt_index_check without heapallindexed := true "
            "misses heap/index inconsistency class"
        )
    if plan.get("os_upgraded") and not plan.get("standby_collation_verified"):
        findings.append(
            "post-OS-upgrade: standby collation verification not recorded "
            "(glibc collation change can corrupt indexes silently)"
        )
    if parent and not plan.get("lock_timeout_set"):
        findings.append(
            "parent-check without lock_timeout: ShareLock wait is unbounded"
        )
    if plan.get("runs_on_primary_by_default"):
        findings.append("amcheck defaults to primary: default target must be a standby")
    return findings


def _self_check():
    good = {
        "target_role": "standby",
        "commands": ["SELECT bt_index_parent_check('i')"],
        "lock_timeout_set": True,
    }
    assert audit(good) == [], audit(good)
    bad = {"target_role": "primary", "commands": ["pg_amcheck --parent-check db"]}
    assert len(audit(bad)) >= 2
    print("pg_amcheck_sharelock_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
