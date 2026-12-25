#!/usr/bin/env python3
"""Jurisdiction-partitioned hosted worlds/blobs guard (#5528).

Hosted worlds and world blobs are partitioned by jurisdiction per
design #3397: every world and blob carries a jurisdiction, blob keys
are jurisdiction-prefixed, cross-partition access is denied, unknown
jurisdictions fail closed, migration re-partitions explicitly, and
any divergence from the design is filed as an amendment, never
silently shipped.
"""

import sys


def check(item):
    findings = []
    jur = item.get("jurisdiction")
    if not jur:
        findings.append("missing jurisdiction")
    if jur and jur not in (item.get("known_jurisdictions") or []):
        findings.append("unknown jurisdiction accepted (must fail closed)")
    if item.get("world_jurisdiction") != jur:
        findings.append("world jurisdiction does not match partition")
    if item.get("blob_jurisdiction") != jur:
        findings.append("blob jurisdiction does not match partition")
    if not item.get("blob_key_jurisdiction_prefixed"):
        findings.append("blob key not jurisdiction-prefixed")
    if item.get("cross_partition_access_allowed"):
        findings.append("cross-partition access allowed")
    if item.get("migration_without_repartition_check"):
        findings.append("migration without re-partition check")
    if item.get("diverges_from_design") and not item.get("amendment_filed"):
        findings.append("design divergence without filed amendment")
    return findings


def _self_check():
    good = {
        "jurisdiction": "us",
        "known_jurisdictions": ["us", "eu"],
        "world_jurisdiction": "us",
        "blob_jurisdiction": "us",
        "blob_key_jurisdiction_prefixed": True,
    }
    assert check(good) == [], check(good)
    assert check(dict(good, cross_partition_access_allowed=True)) != []
    assert (
        check(
            dict(
                good, jurisdiction="xx", world_jurisdiction="xx", blob_jurisdiction="xx"
            )
        )
        != []
    )
    print("jurisdiction_partition_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
