#!/usr/bin/env python3
"""Two-host-plus-backstop mid-partition blob GC proof guard (#22844).

Bounded slice: a GC-safety proof record is admissible only if GC ran
mid-partition across two hosts plus a backstop, collected zero
premature (still-reachable) blobs, and post-heal content-hash
inventories match exactly. Live fixture stays open.
"""

from __future__ import annotations

import re
import sys

HASH_RE = re.compile(r"^[0-9a-f]{64}$")


def validate_proof(record: dict) -> list[str]:
    findings: list[str] = []
    hosts = record.get("hosts") or []
    if len(set(hosts)) < 2:
        findings.append("proof needs two distinct hosts")
    backstop = record.get("backstop")
    if not backstop or backstop in hosts:
        findings.append("proof needs a backstop distinct from both hosts")
    start, end = record.get("partition_start"), record.get("partition_end")
    gc_at = record.get("gc_ran_at")
    if not all(
        isinstance(v, int) and not isinstance(v, bool) for v in (start, end, gc_at)
    ):
        findings.append(
            "partition_start/partition_end/gc_ran_at must be integer stamps"
        )
    elif not start < gc_at < end:
        findings.append(
            f"GC did not run mid-partition (partition {start}..{end}, gc at {gc_at})"
        )
    if not record.get("healed"):
        findings.append("partition never healed: post-heal inventory unproven")
    premature = record.get("premature_collections")
    if premature is None:
        findings.append("premature_collections not recorded (zero must be stated)")
    elif premature != 0:
        findings.append(
            f"{premature} premature collections: GC collected reachable blobs"
        )
    inventories = record.get("post_heal_inventories") or {}
    expected = set(hosts) | ({backstop} if backstop else set())
    if set(inventories) != expected:
        findings.append("post-heal inventory missing for a host/backstop")
    else:
        normalized = []
        for node in sorted(inventories):
            inv = inventories[node]
            if not all(isinstance(h, str) and HASH_RE.match(h) for h in inv):
                findings.append(f"{node}: inventory holds malformed hashes")
            if len(set(inv)) != len(inv):
                findings.append(f"{node}: inventory holds duplicate hashes")
            normalized.append(set(inv))
        if normalized and any(inv != normalized[0] for inv in normalized[1:]):
            findings.append("post-heal content-hash inventories differ across nodes")
        if normalized and not normalized[0]:
            findings.append("post-heal inventory empty: proof exercised no blobs")
    if record.get("gc_collected_count") is None:
        findings.append(
            "gc_collected_count not recorded "
            "(a GC that collected nothing proves nothing)"
        )
    elif record["gc_collected_count"] <= 0:
        findings.append("GC collected nothing: safety claim vacuous")
    return findings


def _record() -> dict:
    inv = ["a" * 64, "b" * 64]
    return {
        "hosts": ["host-a", "host-b"],
        "backstop": "backstop-1",
        "partition_start": 100,
        "partition_end": 200,
        "gc_ran_at": 150,
        "healed": True,
        "premature_collections": 0,
        "gc_collected_count": 3,
        "post_heal_inventories": {
            "host-a": inv,
            "host-b": list(inv),
            "backstop-1": list(inv),
        },
    }


def _self_check() -> int:
    assert validate_proof(_record()) == []
    assert validate_proof(dict(_record(), gc_ran_at=250))
    assert validate_proof(dict(_record(), premature_collections=1))
    print("blob_gc_partition_proof_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
