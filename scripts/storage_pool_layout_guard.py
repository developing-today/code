#!/usr/bin/env python3
"""Storage-pool layout guard (developing-today/code#1813).

Validates a declared cluster storage layout against the design rules:
RAID10 HDD tier for RustFS, striped/mirrored NVMe tiers ("RAID 100":
3 stripes x 2 mirrors), LINSTOR/DRBD cross-machine replication so data
loss needs the same failure on two machines at once, and near-parity
device sizing across hosts. Pure policy core; hardware inventory and
provisioning stay with the umbrella issue.
"""

from __future__ import annotations


def usable_capacity_tb(pool: dict) -> float:
    """Usable TB for a pool: mirrors divide, stripes do not."""
    drives = pool.get("drives") or []
    mirrors = pool.get("mirrors", 1)
    if not drives or mirrors < 1:
        return 0.0
    # A striped/mirrored set is bounded by its smallest member.
    return min(d.get("size_tb", 0) for d in drives) * len(drives) / mirrors


def audit_layout(layout: dict) -> list[str]:
    findings: list[str] = []
    hosts = layout.get("hosts") or []
    pools = layout.get("pools") or []
    if len(hosts) < 3:
        findings.append("layout needs at least 3 hosts for two-machine-loss tolerance")
    names = [p.get("name") for p in pools]
    if len(names) != len(set(names)):
        findings.append("pool names must be unique")
    for pool in pools:
        name = pool.get("name", "<unnamed>")
        drives = pool.get("drives") or []
        stripes, mirrors = pool.get("stripes", 1), pool.get("mirrors", 1)
        if len(drives) != stripes * mirrors:
            findings.append(
                f"{name}: {len(drives)} drives != {stripes} stripes x {mirrors} mirrors"
            )
        if mirrors < 2:
            findings.append(f"{name}: mirrors < 2, one drive death loses the pool")
        sizes = [d.get("size_tb", 0) for d in drives]
        if sizes and min(sizes) <= 0:
            findings.append(f"{name}: every drive needs a positive size_tb")
        if sizes and max(sizes) > min(sizes) * 1.25:
            findings.append(
                f"{name}: drive sizes diverge >25%, parity wasted on smallest member"
            )
        kinds = {d.get("kind") for d in drives}
        if len(kinds) > 1:
            findings.append(
                f"{name}: mixed drive kinds {sorted(k for k in kinds if k)} in one pool"
            )
        tier, consumers = pool.get("tier"), pool.get("consumers") or []
        if tier == "hdd" and "postgres" in consumers:
            findings.append(f"{name}: postgres belongs on an NVMe tier, not HDD")
        if "rustfs" in consumers and tier != "hdd":
            findings.append(f"{name}: rustfs cold buckets belong on the HDD tier")
        replicas = pool.get("replica_hosts") or []
        if len(set(replicas)) < 2:
            findings.append(
                f"{name}: DRBD/LINSTOR replicas must span >=2 distinct hosts"
            )
        unknown = set(replicas) - set(hosts)
        if unknown:
            findings.append(f"{name}: replica hosts not in layout: {sorted(unknown)}")
    # Near parity: per-host total capacity within 25% of the largest.
    totals: dict[str, float] = {}
    for pool in pools:
        for d in pool.get("drives") or []:
            totals[d.get("host")] = totals.get(d.get("host"), 0) + d.get("size_tb", 0)
    if totals and max(totals.values()) > 0:
        smallest = min(totals.get(h, 0) for h in hosts)
        if smallest < max(totals.values()) * 0.75:
            findings.append("host capacities diverge >25%; near-parity goal missed")
    return findings


def _self_check() -> None:
    good = {
        "hosts": ["a", "b", "c"],
        "pools": [
            {
                "name": "hdd-raid10",
                "tier": "hdd",
                "stripes": 3,
                "mirrors": 2,
                "consumers": ["rustfs"],
                "replica_hosts": ["a", "b"],
                "drives": [
                    {"host": h, "kind": "hdd", "size_tb": 16}
                    for h in ("a", "a", "b", "b", "c", "c")
                ],
            }
        ],
    }
    assert audit_layout(good) == [], audit_layout(good)
    assert usable_capacity_tb(good["pools"][0]) == 48.0
    print("storage_pool_layout_guard self-check OK")


if __name__ == "__main__":
    _self_check()
