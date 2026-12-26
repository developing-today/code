#!/usr/bin/env python3
"""journal_byte_checkpoint_guard (#19836). journal byte-growth checkpoint trigger: event limit preserved, soft-byte trigger, measured basis, atomic snapshot, hard cap, durability unchanged. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class JournalByteCheckpointGuardSlice:
    name: str
    event_limit_preserved: bool = False
    soft_byte_trigger: bool = False
    measured_basis: bool = False
    atomic_snapshot: bool = False
    failure_keeps_journal: bool = False
    hard_cap_unchanged: bool = False
    durability_unchanged: bool = False
    no_silent_discard: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.event_limit_preserved:
            f.append(f"{t.name}: default checkpoint_every event limit preserved")
        if not t.soft_byte_trigger:
            f.append(
                f"{t.name}: earlier soft journal-byte trigger for snapshot-capable worlds"
            )
        if not t.measured_basis:
            f.append(
                f"{t.name}: soft target selected from named host-class compaction matrix with bytes/RSS recorded"
            )
        if not t.atomic_snapshot:
            f.append(
                f"{t.name}: snapshot probe and atomic replacement (sibling, sync, rename, dir sync) preserved"
            )
        if not t.failure_keeps_journal:
            f.append(
                f"{t.name}: snapshot failure keeps previous journal authoritative with reason exposed"
            )
        if not t.hard_cap_unchanged:
            f.append(f"{t.name}: no append beyond unchanged 64 MiB hard cap")
        if not t.durability_unchanged:
            f.append(
                f"{t.name}: JournalAckMode::Sync unchanged, no automatic batched acks"
            )
        if not t.no_silent_discard:
            f.append(f"{t.name}: events never silently discarded")
    return f


def _sound():
    return JournalByteCheckpointGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([JournalByteCheckpointGuardSlice("s2")])
    print("journal_byte_checkpoint_guard self-check OK")


if __name__ == "__main__":
    _self_check()
