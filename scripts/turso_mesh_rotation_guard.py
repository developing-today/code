#!/usr/bin/env python3
"""Turso mesh rotation guard (#13456).

Class-B general Turso DBs ride the 14-day mesh cycle as
restic deltas (stream-zstd) into the R2 restic-turso-mesh
repository: the DB list is enumerated at run time (never
hard-coded), divided into 14 daily cohorts with stable
name-hash assignment, each DB snapshotted once per 14 days.
A failed export stays in the retry list and is named; a
cohort miss never silently drops a database.  Pure decision
core; the live leg stays with the umbrella.
"""
from __future__ import annotations

import hashlib
from dataclasses import dataclass

COHORTS = 14
CYCLE_DAYS = 14


def cohort_for(db_name: str) -> int:
    digest = hashlib.sha256(db_name.encode()).hexdigest()
    return int(digest[:8], 16) % COHORTS


@dataclass(frozen=True)
class RotationRun:
    run_id: str
    db_list_enumerated_at_runtime: bool = True
    hard_coded_db_list: bool = False
    cohort_count: int = COHORTS
    cohort_assignment_stable: bool = True
    snapshot_format: str = "stream-zstd"
    failed_export_in_retry_list: bool = True
    failed_export_named: bool = True
    cohort_miss_silent: bool = False
    last_success_tracked_per_db: bool = True
    schedule_registry_row: bool = True
    secrets_by_name_only: bool = True


def validate(runs) -> list:
    findings = []
    for r in runs:
        if not r.db_list_enumerated_at_runtime or r.hard_coded_db_list:
            findings.append(
                f"{r.run_id}: DB list is enumerated from "
                f"`turso db list` at run time, never hard-coded")
        if r.cohort_count != COHORTS:
            findings.append(
                f"{r.run_id}: class-B set divides into "
                f"{COHORTS} daily cohorts, not {r.cohort_count}")
        if not r.cohort_assignment_stable:
            findings.append(
                f"{r.run_id}: cohort assignment is stable by "
                f"database name hash")
        if r.snapshot_format != "stream-zstd":
            findings.append(
                f"{r.run_id}: snapshots are restic deltas "
                f"(stream-zstd), not {r.snapshot_format!r}")
        if not r.failed_export_in_retry_list:
            findings.append(
                f"{r.run_id}: a DB whose export fails stays "
                f"in the retry list for the next night")
        if not r.failed_export_named:
            findings.append(
                f"{r.run_id}: a failed export is named in "
                f"the run record")
        if r.cohort_miss_silent:
            findings.append(
                f"{r.run_id}: a cohort miss must never "
                f"silently drop a database")
        if not r.last_success_tracked_per_db:
            findings.append(
                f"{r.run_id}: per-database last-success is "
                f"tracked across cohort runs")
        if not r.schedule_registry_row:
            findings.append(
                f"{r.run_id}: schedule lands its "
                f"doc/fleet-schedule-registry.md row in the "
                f"same PR")
        if not r.secrets_by_name_only:
            findings.append(
                f"{r.run_id}: secrets by name only "
                f"(Bitwarden at runtime)")
    return findings


def _self_check() -> None:
    assert validate([RotationRun("r1")]) == []
    assert cohort_for("db-a") == cohort_for("db-a")
    assert 0 <= cohort_for("db-b") < COHORTS
    print("turso_mesh_rotation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
