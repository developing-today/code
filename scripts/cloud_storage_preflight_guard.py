#!/usr/bin/env python3
"""Cloud-backed storage evidence preflight guard (#10187).

The D1/R2 evidence run is contingent: it may start only after
approved credentials, a finite spend cap, a named region, and a
representative corpus snapshot/digest exist; fixture-only tests
make no cloud call. Published evidence carries raw measurements,
dated price, durability and source metadata, and never evaluates
recall or recommends shards. Pure core; live cloud run stays with
the umbrella.
"""
from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class CloudRun:
    name: str
    credentials_approved: bool = True
    spend_cap_usd: float | None = 50.0
    region: str | None = "wnam"
    corpus_digest: str | None = "sha256:abc"
    fixture_only: bool = False
    cloud_calls: int = 1
    raw_measurements: bool = True
    price_dated: bool = True
    durability_metadata: bool = True
    source_metadata: bool = True
    recall_evaluated: bool = False
    shard_recommended: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.fixture_only:
            if not it.credentials_approved:
                f.append(f"{p} cloud run without approved credentials")
            if it.spend_cap_usd is None or it.spend_cap_usd <= 0:
                f.append(f"{p} cloud run without a finite positive "
                         f"spend cap")
            if not it.region:
                f.append(f"{p} cloud run without a named region")
            if not it.corpus_digest:
                f.append(f"{p} cloud run without a corpus "
                         f"snapshot/digest")
        if it.fixture_only and it.cloud_calls:
            f.append(f"{p} fixture-only run made {it.cloud_calls} "
                     f"cloud calls")
        if not it.raw_measurements:
            f.append(f"{p} evidence without raw measurements")
        if not it.price_dated:
            f.append(f"{p} price metadata not dated")
        if not it.durability_metadata:
            f.append(f"{p} durability metadata missing")
        if not it.source_metadata:
            f.append(f"{p} source metadata missing")
        if it.recall_evaluated:
            f.append(f"{p} recall evaluated; out of scope for this run")
        if it.shard_recommended:
            f.append(f"{p} shard recommended; out of scope for this run")
    return f


def _self_check():
    assert validate([CloudRun("d1")]) == []
    assert validate([CloudRun("d1", spend_cap_usd=None)])
    assert validate([CloudRun("d1", fixture_only=True, cloud_calls=1)])
    assert validate([CloudRun("d1", recall_evaluated=True)])
    print("cloud_storage_preflight_guard self-check OK")


if __name__ == "__main__":
    _self_check()
