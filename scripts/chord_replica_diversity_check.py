#!/usr/bin/env python3
"""Consistent-hash / Chord successor-list failure-domain diversity check (#25579).

Replica selectors must deduplicate successor lists by physical failure
domain (host/rack/AZ), not raw virtual-node id: three vnodes on one host
are one failure, not three replicas. DHT membership/join endpoints must
require authentication.
"""

import sys

DOMAINS = ("host", "rack", "az")


def audit(topology):
    findings = []
    if not isinstance(topology, dict):
        return ["topology: not a mapping"]
    nodes = topology.get("nodes") or []
    by_id = {}
    for node in nodes:
        if not isinstance(node, dict) or not node.get("id"):
            findings.append("node: missing id")
            continue
        if node["id"] in by_id:
            findings.append(f"node {node['id']}: duplicate node id")
        by_id[node["id"]] = node
        for domain in DOMAINS:
            if not node.get(domain):
                findings.append(
                    f"node {node['id']}: missing {domain} failure-domain label "
                    "(unknown domain never counts as diverse)"
                )
    rf = topology.get("replication_factor")
    if not isinstance(rf, int) or rf < 1:
        findings.append("replication_factor: missing or < 1")
        rf = None
    successors = topology.get("successor_lists") or {}
    if not successors:
        findings.append("successor_lists: none supplied, diversity unverified")
    for owner, lst in successors.items():
        if owner not in by_id:
            findings.append(f"successor list {owner}: owner not in node set")
        seen_ids = set()
        seen = {d: {} for d in DOMAINS}
        distinct_hosts = set()
        for entry in lst or []:
            nid = entry.get("id") if isinstance(entry, dict) else entry
            vnode = entry.get("vnode") if isinstance(entry, dict) else None
            if nid == owner:
                findings.append(f"{owner}: successor list contains itself")
            if nid in seen_ids and vnode is None:
                findings.append(f"{owner}: duplicate successor {nid}")
            seen_ids.add(nid)
            node = by_id.get(nid)
            if node is None:
                findings.append(f"{owner}: successor {nid} unknown node")
                continue
            if node.get("host"):
                distinct_hosts.add(node["host"])
            for domain in DOMAINS:
                value = node.get(domain)
                if not value:
                    continue
                if value in seen[domain] and seen[domain][value] != nid:
                    findings.append(
                        f"{owner}: successors {seen[domain][value]} and {nid} "
                        f"share {domain} {value} (vnode dedupe is not "
                        "failure-domain diversity)"
                    )
                elif value in seen[domain] and vnode is not None:
                    findings.append(
                        f"{owner}: multiple vnodes of {nid} in successor list "
                        f"share {domain} {value}"
                    )
                seen[domain].setdefault(value, nid)
        if rf is not None and len(distinct_hosts) < rf:
            findings.append(
                f"{owner}: only {len(distinct_hosts)} distinct host(s) for "
                f"replication_factor {rf}"
            )
    join = topology.get("join_policy") or {}
    if not join.get("authenticated"):
        findings.append("join_policy: DHT membership join is not authenticated")
    if join.get("authenticated") and not join.get("credential_type"):
        findings.append("join_policy: authenticated join names no credential type")
    if join.get("allow_anonymous_fallback"):
        findings.append("join_policy: anonymous fallback defeats authenticated join")
    return findings


def _self_check():
    good = {
        "replication_factor": 2,
        "nodes": [
            {"id": "a", "host": "h1", "rack": "r1", "az": "z1"},
            {"id": "b", "host": "h2", "rack": "r2", "az": "z2"},
            {"id": "c", "host": "h3", "rack": "r3", "az": "z3"},
        ],
        "successor_lists": {"a": ["b", "c"]},
        "join_policy": {"authenticated": True, "credential_type": "mtls"},
    }
    assert audit(good) == [], audit(good)
    bad = dict(
        good, successor_lists={"a": ["b", "b"]}, join_policy={"authenticated": False}
    )
    assert len(audit(bad)) >= 2
    print("chord_replica_diversity_check self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
