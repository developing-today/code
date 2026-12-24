#!/usr/bin/env python3
"""Entity-group boundary sizing + coordinator fallback checks (#25395).

Megastore-style entity groups: all entities in a group replicate
together and writes serialize through one Paxos instance, so an
oversized or hot group becomes a contention and tail-latency
bottleneck, and a coordinator serving reads from a stale local
replica breaks the group's consistency story. This guard pins the
design-template contract: a group declares bounded entity count,
bytes, and write rate; boundary keys are declared so the group can
split; coordinator membership fallback is fenced by a membership
epoch and a staleness bound, and never serves a read-your-writes
request from a replica that cannot prove freshness. Pure stdlib.
"""

from __future__ import annotations

MAX_ENTITIES = 10_000
MAX_GROUP_BYTES = 100 * 1024 * 1024
MAX_WRITE_QPS = 1_000
MAX_STALE_MS = 5_000


def check_group(spec):
    """spec: dict describing one entity group design.

    Required: name, entity_count, group_bytes, write_qps,
    boundary_keys (list), coordinator {epoch_fencing: bool,
    fallback: 'none'|'stale-local', max_stale_ms, read_your_writes:
    'coordinator'|'any-replica'}.
    """
    findings = []
    name = spec.get("name") or "<unnamed>"
    for field, cap in (
        ("entity_count", MAX_ENTITIES),
        ("group_bytes", MAX_GROUP_BYTES),
        ("write_qps", MAX_WRITE_QPS),
    ):
        value = spec.get(field)
        if value is None:
            findings.append(f"{name}:missing-{field}")
        elif value > cap:
            findings.append(f"{name}:hot-group-{field}:{value}>{cap}")
    if not spec.get("boundary_keys"):
        findings.append(f"{name}:no-boundary-keys-cannot-split")
    coord = spec.get("coordinator") or {}
    if coord.get("fallback") == "stale-local":
        if not coord.get("epoch_fencing"):
            findings.append(f"{name}:fallback-without-epoch-fencing")
        stale = coord.get("max_stale_ms")
        if stale is None or stale > MAX_STALE_MS:
            findings.append(f"{name}:fallback-staleness-unbounded:{stale}")
        if coord.get("read_your_writes") == "any-replica":
            findings.append(f"{name}:read-your-writes-on-stale-replica")
    elif coord.get("fallback") not in (None, "none"):
        findings.append(f"{name}:unknown-fallback:{coord.get('fallback')}")
    return sorted(findings)


def check_design(specs):
    findings = []
    seen = set()
    for spec in specs:
        if spec.get("name") in seen:
            findings.append(f"duplicate-group:{spec.get('name')}")
        seen.add(spec.get("name"))
        findings.extend(check_group(spec))
    return sorted(findings)


def _self_check():
    good = {
        "name": "user",
        "entity_count": 500,
        "group_bytes": 10 * 1024 * 1024,
        "write_qps": 50,
        "boundary_keys": ["user_id"],
        "coordinator": {
            "fallback": "stale-local",
            "epoch_fencing": True,
            "max_stale_ms": 1000,
            "read_your_writes": "coordinator",
        },
    }
    assert check_group(good) == []
    hot = dict(good, write_qps=MAX_WRITE_QPS + 1, boundary_keys=[])
    assert len(check_group(hot)) == 2
    print("entity_group_boundary_guard self-check ok")


if __name__ == "__main__":
    _self_check()
