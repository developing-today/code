#!/usr/bin/env python3
"""Guard for secret-bearing monolith chunk remediation (#12406).

Dry-run first: a no-write source-to-destination mapping with checksums for
every inventoried chunk. Destination content and vectors verify before any
visibility switch; wrong-tier copies are purged from internal search,
replicas, and caches leaving only trace-safe tombstones. On any failure the
source stays unavailable to ordinary search — never a fallback to internal
exposure, never silent deletion.
"""

from __future__ import annotations


def check_plan(plan: dict) -> list[str]:
    findings: list[str] = []
    inventoried = plan.get("chunks_inventoried")
    mapped = plan.get("chunks_mapped")
    if not isinstance(inventoried, int) or inventoried <= 0:
        findings.append("inventory must count the confirmed secret-bearing chunks")
    elif mapped != inventoried:
        findings.append(f"mapping covers {mapped} of {inventoried} inventoried chunks")
    if not plan.get("dry_run_first"):
        findings.append("remediation runs behind an explicit dry-run before any write")
    if plan.get("dry_run_writes"):
        findings.append("dry-run mapping must be no-write")
    if not plan.get("mapping_checksums"):
        findings.append("source-to-destination mapping must carry checksums")
    if not plan.get("destination_verified_before_visibility"):
        findings.append(
            "verify secret-tier destination content and vectors before visibility switch"
        )
    if not plan.get("local_secret_embedder"):
        findings.append("secret-tier vectors must use the local secret embedder path")
    for surface in ("internal_search", "replicas", "caches"):
        if not plan.get(f"purged_{surface}"):
            findings.append(f"wrong-tier copies must be removed from {surface}")
    if not plan.get("trace_safe_tombstones_only"):
        findings.append("only trace-safe tombstones may remain after purge")
    if plan.get("fallback_to_internal_exposure"):
        findings.append("failed migration must never fall back to internal exposure")
    if plan.get("silent_deletion"):
        findings.append(
            "failed migration must never silently delete; report unresolved"
        )
    if not plan.get("source_unavailable_on_failure"):
        findings.append("on failure the source stays unavailable to ordinary search")
    if not plan.get("post_run_absence_proven"):
        findings.append("post-run checks must prove absence from internal retrieval")
    if not plan.get("resume_and_audit_tests"):
        findings.append("dry-run, interruption/resume, and audit tests must pass")
    return findings


def _self_check() -> None:
    good = {
        "chunks_inventoried": 638,
        "chunks_mapped": 638,
        "dry_run_first": True,
        "mapping_checksums": True,
        "destination_verified_before_visibility": True,
        "local_secret_embedder": True,
        "purged_internal_search": True,
        "purged_replicas": True,
        "purged_caches": True,
        "trace_safe_tombstones_only": True,
        "source_unavailable_on_failure": True,
        "post_run_absence_proven": True,
        "resume_and_audit_tests": True,
    }
    assert check_plan(good) == [], check_plan(good)
    print("secret_chunk_remediation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
