#!/usr/bin/env python3
"""Bedside release evidence guard (#9371, BA-W07).

Backend integration / private release: dedicated backend and
Turso isolation, native cf deployment (not Wrangler), no
dual-write promises, old D1 / new Turso inventoried
separately, rehearsed additive migrations and backup/restore,
rollback never silently overwriting newer data, no public
access or Atlas ingestion, every BA id with evidence or an
explicit disposition, and no all-feature claim while external
gates remain blocked.  Pure decision core; live wiring stays
with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

RESTORE_FIELDS = ("ids", "counts", "placements",
                  "annotations", "event_versions")


@dataclass(frozen=True)
class ReleaseEvidence:
    release_id: str
    backend_isolated: bool = True
    deploy_tool: str = "native-cf"
    dual_write_promised: bool = False
    inventories_separate: bool = True
    migration_rehearsed: bool = True
    restore_preserves: tuple = RESTORE_FIELDS
    unauthorized_direct_fails: bool = True
    retry_duplicates_write: bool = False
    client_compat_bounded: bool = True
    rollback_overwrites_newer: bool = False
    public_access: bool = False
    atlas_ingestion: bool = False
    ba_matrix_complete: bool = True
    all_feature_claim: bool = False
    external_gates_blocked: bool = False
    app_pr_receipt: str = "pr-1"
    deploy_receipt: str = "deploy-1"


def validate(releases) -> list:
    findings = []
    for r in releases:
        if not r.backend_isolated:
            findings.append(
                f"{r.release_id}: dedicated backend/Turso "
                f"isolation must be retained")
        if r.deploy_tool != "native-cf":
            findings.append(
                f"{r.release_id}: deployment is native cf, "
                f"not {r.deploy_tool!r}")
        if r.dual_write_promised:
            findings.append(
                f"{r.release_id}: provider placement must "
                f"not promise dual-write")
        if not r.inventories_separate:
            findings.append(
                f"{r.release_id}: old D1 and new Turso are "
                f"inventoried separately")
        if not r.migration_rehearsed:
            findings.append(
                f"{r.release_id}: additive migration and "
                f"backup/restore must be rehearsed")
        missing = [f for f in RESTORE_FIELDS
                   if f not in r.restore_preserves]
        if missing:
            findings.append(
                f"{r.release_id}: restore rehearsal must "
                f"preserve {', '.join(missing)}")
        if not r.unauthorized_direct_fails:
            findings.append(
                f"{r.release_id}: unauthorized direct "
                f"Worker calls must fail")
        if r.retry_duplicates_write:
            findings.append(
                f"{r.release_id}: retries must not "
                f"duplicate writes")
        if not r.client_compat_bounded:
            findings.append(
                f"{r.release_id}: old/new client "
                f"compatibility must be bounded")
        if r.rollback_overwrites_newer:
            findings.append(
                f"{r.release_id}: rollback must not "
                f"silently overwrite newer data")
        if r.public_access or r.atlas_ingestion:
            findings.append(
                f"{r.release_id}: private release only — "
                f"no public access or Atlas ingestion")
        if not r.ba_matrix_complete:
            findings.append(
                f"{r.release_id}: every BA id needs "
                f"evidence or an explicit disposition")
        if r.all_feature_claim and r.external_gates_blocked:
            findings.append(
                f"{r.release_id}: no all-feature claim "
                f"while external gates remain blocked")
        if not r.app_pr_receipt.strip() \
                or not r.deploy_receipt.strip() \
                or r.app_pr_receipt == r.deploy_receipt:
            findings.append(
                f"{r.release_id}: application PR and "
                f"deployment need distinct receipts")
    return findings


def _self_check() -> None:
    assert validate([ReleaseEvidence("r1")]) == []
    assert validate([ReleaseEvidence(
        "r2", deploy_tool="wrangler")])
    print("bedside_release_evidence_guard self-check OK")


if __name__ == "__main__":
    _self_check()
