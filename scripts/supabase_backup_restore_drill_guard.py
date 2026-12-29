#!/usr/bin/env python3
"""Supabase backup restore-drill guard (#3860).

Staging uploads leaked and were never reconciled; the multipart,
abort, finalize, and reconcile slices cover the upload side. This
core names the restore side: a drill is fresh, restores into an
isolated target (never production), verifies object checksums
against the manifest, and the newest restorable snapshot is inside
the RPO bound. Live drills stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_DRILL_AGE_DAYS = 30
MAX_RPO_HOURS = 24


@dataclass(frozen=True)
class RestoreDrill:
    bucket: str
    drill_age_days: float = 7.0
    isolated_target: bool = True
    checksum_mismatches: int = 0
    objects_verified: int = 100
    newest_snapshot_age_hours: float = 6.0
    drill_succeeded: bool = True


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.bucket}:"
        if r.drill_age_days < 0:
            f.append(f"{p} drill age cannot be negative")
        if r.drill_age_days > MAX_DRILL_AGE_DAYS:
            f.append(
                f"{p} last restore drill {r.drill_age_days}d ago exceeds {MAX_DRILL_AGE_DAYS}d bound; backups are unproven"
            )
        if not r.isolated_target:
            f.append(f"{p} restore drill target is not isolated from production")
        if r.checksum_mismatches > 0:
            f.append(
                f"{p} {r.checksum_mismatches} object checksum mismatch(es) against the manifest"
            )
        if r.objects_verified <= 0:
            f.append(
                f"{p} drill verified zero objects; an empty restore proves nothing"
            )
        if r.newest_snapshot_age_hours < 0:
            f.append(f"{p} snapshot age cannot be negative")
        if r.newest_snapshot_age_hours > MAX_RPO_HOURS:
            f.append(
                f"{p} newest restorable snapshot {r.newest_snapshot_age_hours}h old exceeds {MAX_RPO_HOURS}h RPO"
            )
        if not r.drill_succeeded:
            f.append(
                f"{p} last restore drill failed and has not been superseded by a success"
            )
    return f


def _self_check():
    assert validate([RestoreDrill("backups")]) == []
    assert validate(
        [
            RestoreDrill(
                "backups",
                drill_age_days=90,
                isolated_target=False,
                checksum_mismatches=3,
            )
        ]
    )
    print("supabase_backup_restore_drill_guard self-check OK")


if __name__ == "__main__":
    _self_check()
