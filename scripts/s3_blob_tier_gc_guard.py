#!/usr/bin/env python3
"""S3 blob tier + cross-namespace reachability GC policy core (#22834).

Bounded slice: hash-keyed S3-compatible tier behind content_store.rs
(local disk tier 1), journal hash-verified replay before a tier-2 blob
is served, and GC that only collects blobs unreachable from every
namespace's journal after a grace period. Live wiring stays open.
"""

from __future__ import annotations

import re
import sys

HASH_RE = re.compile(r"^[0-9a-f]{64}$")
MIN_GRACE_SECONDS = 86_400


def validate_tier_plan(plan: dict) -> list[str]:
    findings: list[str] = []
    if plan.get("tier1") != "local-disk":
        findings.append("tier 1 must be local disk")
    if plan.get("tier2") != "s3-compatible":
        findings.append("tier 2 must be S3-compatible object storage")
    if plan.get("key_scheme") != "content-hash":
        findings.append(
            "tier-2 keys must be the content hash alone "
            "(namespace in the key defeats cross-namespace dedupe)"
        )
    if plan.get("serve_tier2_without_journal_replay"):
        findings.append(
            "tier-2 blob served without journal hash-verified replay refused"
        )
    if not plan.get("journal_hash_verified_replay"):
        findings.append("journal hash-verified replay must be declared")
    if not plan.get("verify_hash_on_read"):
        findings.append("hash must be verified on every tier-2 read")
    grace = plan.get("gc_grace_seconds")
    if (
        not isinstance(grace, int)
        or isinstance(grace, bool)
        or grace < MIN_GRACE_SECONDS
    ):
        findings.append(f"gc_grace_seconds must be an integer >= {MIN_GRACE_SECONDS}")
    if not plan.get("gc_reachability_source") == "all-namespace-journals":
        findings.append(
            "GC reachability must come from all namespace journals, "
            "not one namespace or a directory listing"
        )
    return findings


def gc_candidates(
    blobs: list[dict],
    reachable: set[str],
    namespaces_complete: bool,
    now: int,
    grace_seconds: int = MIN_GRACE_SECONDS,
) -> tuple[list[str], list[str]]:
    """Return (collectable hashes, findings). Refuses on incomplete inventory."""
    findings: list[str] = []
    if not namespaces_complete:
        return [], [
            "namespace inventory incomplete: GC refused "
            "(an unseen namespace may still reach any blob)"
        ]
    if grace_seconds < MIN_GRACE_SECONDS:
        return [], [
            f"grace {grace_seconds}s below minimum {MIN_GRACE_SECONDS}s: GC refused"
        ]
    collectable: list[str] = []
    seen: set[str] = set()
    for blob in blobs:
        digest = blob.get("hash", "")
        if not HASH_RE.match(digest):
            findings.append(f"malformed blob hash refused: {digest!r}")
            continue
        if digest in seen:
            findings.append(f"duplicate blob entry: {digest}")
            continue
        seen.add(digest)
        if digest in reachable:
            continue
        unref_since = blob.get("unreferenced_since")
        if not isinstance(unref_since, int) or isinstance(unref_since, bool):
            findings.append(f"blob {digest} has no unreferenced_since stamp: kept")
            continue
        if now - unref_since >= grace_seconds:
            collectable.append(digest)
    return sorted(collectable), findings


def _self_check() -> int:
    plan = {
        "tier1": "local-disk",
        "tier2": "s3-compatible",
        "key_scheme": "content-hash",
        "journal_hash_verified_replay": True,
        "verify_hash_on_read": True,
        "gc_grace_seconds": MIN_GRACE_SECONDS,
        "gc_reachability_source": "all-namespace-journals",
    }
    assert validate_tier_plan(plan) == []
    assert validate_tier_plan(dict(plan, key_scheme="namespace/hash"))
    h = "a" * 64
    got, findings = gc_candidates(
        [{"hash": h, "unreferenced_since": 0}], set(), True, MIN_GRACE_SECONDS
    )
    assert got == [h] and findings == []
    got, _ = gc_candidates([{"hash": h, "unreferenced_since": 0}], {h}, True, 10**9)
    assert got == []
    print("s3_blob_tier_gc_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
