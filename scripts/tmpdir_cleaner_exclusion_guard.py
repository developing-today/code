#!/usr/bin/env python3
"""TMPDIR cleaner exclusion guard (#1862).

Repos under $TMPDIR lost HEAD/config/refs to a cleaner. Distinct
from the durable-root, repo-sweep, and clone-integrity slices: this
core names the cleaner's own exclusion contract — every live repo
root is on the exclusion list, the list is fresh, a dry-run manifest
precedes deletion, nothing outside the allowlist is deleted, and
the age threshold is never shorter than a day. Live cleaner config
stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MIN_AGE_HOURS = 24
MAX_EXCLUSION_AGE_HOURS = 24


@dataclass(frozen=True)
class CleanerRun:
    cleaner: str
    live_roots: int = 3
    excluded_roots: int = 3
    exclusion_age_hours: float = 1.0
    dry_run_manifest: bool = True
    deletions_outside_allowlist: int = 0
    age_threshold_hours: float = 72.0
    deleted_inside_git: int = 0


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.cleaner}:"
        if r.live_roots < 0 or r.excluded_roots < 0:
            f.append(f"{p} root counts cannot be negative")
        if r.excluded_roots < r.live_roots:
            f.append(
                f"{p} {r.live_roots - r.excluded_roots} live repo root(s) missing from cleaner exclusions"
            )
        if r.exclusion_age_hours < 0:
            f.append(f"{p} exclusion list age cannot be negative")
        if r.exclusion_age_hours > MAX_EXCLUSION_AGE_HOURS:
            f.append(
                f"{p} exclusion list {r.exclusion_age_hours}h old exceeds {MAX_EXCLUSION_AGE_HOURS}h; new roots may be unprotected"
            )
        if not r.dry_run_manifest:
            f.append(f"{p} deletion ran without a dry-run manifest")
        if r.deletions_outside_allowlist > 0:
            f.append(
                f"{p} {r.deletions_outside_allowlist} deletion(s) outside the allowlist"
            )
        if r.age_threshold_hours < MIN_AGE_HOURS:
            f.append(
                f"{p} age threshold {r.age_threshold_hours}h under {MIN_AGE_HOURS}h minimum; active work can be reaped"
            )
        if r.deleted_inside_git > 0:
            f.append(f"{p} {r.deleted_inside_git} deletion(s) inside a .git directory")
    return f


def _self_check():
    assert validate([CleanerRun("tmp-clean")]) == []
    assert validate(
        [
            CleanerRun(
                "tmp-clean",
                excluded_roots=1,
                dry_run_manifest=False,
                deleted_inside_git=2,
            )
        ]
    )
    print("tmpdir_cleaner_exclusion_guard self-check OK")


if __name__ == "__main__":
    _self_check()
