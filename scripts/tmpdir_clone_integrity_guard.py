#!/usr/bin/env python3
"""TMPDIR clone integrity guard (#1862).

Clones under a temp dir lost .git/HEAD, config and loose refs to an
unidentified sweeper while objects/packed-refs survived. Core rules:
a temp clone is sound only with HEAD+config present (or a recorded
repair), loose refs or packed-refs covering HEAD, no cleaner may
delete files inside .git (whole-entry removal only), age-based
temp cleaners must exclude live clone roots, and staged work in a
temp clone needs a backup outside TMPDIR. Pure core; live wiring
stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class TempClone:
    clone_id: str
    head_present: bool = False
    config_present: bool = False
    loose_refs_present: bool = False
    packed_refs_cover_head: bool = False
    repair_recorded: bool = False
    cleaner_deletes_inside_git: bool = False
    age_cleaner_excludes_live_roots: bool = False
    staged_work: bool = False
    staged_backup_outside_tmp: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for c in items:
        if c.clone_id in seen:
            f.append(f"{c.clone_id}: duplicate clone id")
        seen.add(c.clone_id)
        if not c.head_present and not c.repair_recorded:
            f.append(f"{c.clone_id}: .git/HEAD missing without recorded repair")
        if not c.config_present and not c.repair_recorded:
            f.append(f"{c.clone_id}: .git/config missing without recorded repair")
        if not c.loose_refs_present and not c.packed_refs_cover_head:
            f.append(f"{c.clone_id}: no loose refs and packed-refs does not cover HEAD")
        if c.cleaner_deletes_inside_git:
            f.append(
                f"{c.clone_id}: cleaner must remove whole entries, never files inside .git"
            )
        if not c.age_cleaner_excludes_live_roots:
            f.append(
                f"{c.clone_id}: age-based temp cleaner must exclude live clone roots"
            )
        if c.staged_work and not c.staged_backup_outside_tmp:
            f.append(
                f"{c.clone_id}: staged work in TMPDIR clone needs backup outside TMPDIR"
            )
    return f


def _sound():
    return TempClone("c1", True, True, True, True, False, False, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([TempClone("c2")])
    print("tmpdir_clone_integrity_guard self-check OK")


if __name__ == "__main__":
    _self_check()
