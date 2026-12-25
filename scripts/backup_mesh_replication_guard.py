#!/usr/bin/env python3
"""Backup mesh replication guard (#13457).

Mesh replication legs: restic copy of the restic-turso-mesh
snapshots from R2 to the laptop-local and Google Drive restic
repositories, so every store holds the full snapshot set and
any one can rebuild the others.  Replication runs after the
nightly Turso->R2 cohort, never blocks the next ingest, and
retention (keep-daily 7 / keep-weekly 8 / keep-monthly 12) is
applied identically in all three repos, R2 first.  Pure
decision core; live replication stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

STORES = ("r2", "laptop", "drive")
RETENTION = {"daily": 7, "weekly": 8, "monthly": 12}


@dataclass(frozen=True)
class ReplicationLeg:
    leg_id: str
    source: str = "r2"
    target: str = "laptop"
    runs_after_ingest: bool = True
    failure_blocks_ingest: bool = False
    failure_named_in_record: bool = True
    retention: tuple = (7, 8, 12)
    forget_prune_order: int = 1
    schedule_registry_row: bool = True
    secrets_by_name_only: bool = True


def validate(legs) -> list:
    findings = []
    targets = set()
    for leg in legs:
        if leg.source not in STORES or leg.target not in STORES:
            findings.append(
                f"{leg.leg_id}: mesh stores are {STORES}, not "
                f"{leg.source!r}->{leg.target!r}")
            continue
        if leg.source == leg.target:
            findings.append(
                f"{leg.leg_id}: replication leg must copy to a "
                f"different store")
        targets.add(leg.target)
        if not leg.runs_after_ingest:
            findings.append(
                f"{leg.leg_id}: replication runs after the "
                f"nightly Turso->R2 cohort completes")
        if leg.failure_blocks_ingest:
            findings.append(
                f"{leg.leg_id}: a replication failure never "
                f"blocks the next night's ingest leg")
        if not leg.failure_named_in_record:
            findings.append(
                f"{leg.leg_id}: replication failure must be "
                f"named in the run record and watchdog")
        if tuple(leg.retention) != (RETENTION["daily"],
                                     RETENTION["weekly"],
                                     RETENTION["monthly"]):
            findings.append(
                f"{leg.leg_id}: retention is keep-daily 7 / "
                f"keep-weekly 8 / keep-monthly 12, identical "
                f"in all three repos")
        if leg.target == "r2" and leg.forget_prune_order != 0:
            findings.append(
                f"{leg.leg_id}: forget/prune runs in R2 first")
        if leg.target != "r2" and leg.forget_prune_order == 0:
            findings.append(
                f"{leg.leg_id}: forget/prune runs in R2 first, "
                f"then copies")
        if not leg.schedule_registry_row:
            findings.append(
                f"{leg.leg_id}: schedule lands its "
                f"doc/fleet-schedule-registry.md row in the "
                f"same PR")
        if not leg.secrets_by_name_only:
            findings.append(
                f"{leg.leg_id}: secrets by name only "
                f"(Bitwarden at runtime)")
    missing = {"laptop", "drive"} - targets
    if legs and missing:
        findings.append(
            f"mesh incomplete: no replication leg to "
            f"{sorted(missing)}; every store must hold the "
            f"full snapshot set")
    return findings


def _self_check() -> None:
    legs = [ReplicationLeg("l1", target="laptop"),
            ReplicationLeg("l2", target="drive")]
    assert validate(legs) == []
    assert validate([ReplicationLeg("l3", target="laptop")])
    print("backup_mesh_replication_guard self-check ok")


if __name__ == "__main__":
    _self_check()
