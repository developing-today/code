#!/usr/bin/env python3
"""Hosted-world multi-node session guard (#6285).

New angle vs hosted_world_migration_plan.py (custody transfer):
many-node operation — a world in a multi-node session keeps one
identity, replicas stay within a lag bound, migration between hosts
preserves session membership, and p2p behavior equals hosted
behavior (Phase 14 principles, #1240). The hosted instance is a
backstop, never a requirement.
"""

from __future__ import annotations

MAX_REPLICA_LAG_S = 30.0


def validate(session: dict) -> list[str]:
    findings = []
    nodes = session.get("nodes") or []
    if len(nodes) < 2:
        findings.append("multi-node session lists fewer than two nodes")
    ids = [n.get("node_id") for n in nodes]
    if len(set(ids)) != len(ids):
        findings.append("duplicate node ids in session")
    if not session.get("world_id"):
        findings.append("world identity not recorded")
    primaries = [n for n in nodes if n.get("role") == "primary"]
    if len(primaries) != 1:
        findings.append(f"exactly one primary required, found {len(primaries)}")
    for n in nodes:
        if n.get("role") == "replica":
            lag = n.get("lag_s")
            if lag is None:
                findings.append(f"replica {n.get('node_id')} lag unmeasured")
            elif lag > MAX_REPLICA_LAG_S:
                findings.append(f"replica {n.get('node_id')} lag over bound")
    migration = session.get("migration") or {}
    if migration:
        if migration.get("world_id_before") != migration.get("world_id_after"):
            findings.append("migration changed world identity")
        if not migration.get("membership_preserved"):
            findings.append("migration did not preserve session membership")
        if migration.get("source_still_primary"):
            findings.append("source still primary after migration (split brain)")
    if session.get("p2p_behavior_differs"):
        findings.append("p2p behavior differs from hosted behavior")
    if session.get("hosted_required"):
        findings.append("hosted instance treated as a requirement, not a backstop")
    if not session.get("local_first"):
        findings.append("local-first operation not preserved")
    return findings


def _good() -> dict:
    return {
        "world_id": "w1",
        "nodes": [
            {"node_id": "laptop", "role": "primary"},
            {"node_id": "home", "role": "replica", "lag_s": 2.0},
        ],
        "migration": {
            "world_id_before": "w1",
            "world_id_after": "w1",
            "membership_preserved": True,
            "source_still_primary": False,
        },
        "local_first": True,
    }


def main() -> int:
    assert validate(_good()) == []
    bad = _good()
    bad["hosted_required"] = True
    assert any("backstop" in f for f in validate(bad))
    print("hosted_world_multinode_session_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
