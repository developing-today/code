#!/usr/bin/env python3
"""archived_app_offline_recovery_guard (#22587). archived app recovered on clean offline host from rights-cleared local dependencies. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class ArchivedAppOfflineRecoveryGuardSlice:
    name: str
    clean_offline_host: bool = False
    local_bytes_not_just_ids: bool = False
    rights_cleared_deps: bool = False
    guest_host_abi_recorded: bool = False
    two_io_examples: bool = False
    documented_action_export: bool = False
    rebuild_path_recorded: bool = False
    licenses_recorded: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.clean_offline_host:
            f.append(
                f"{t.name}: recovery proven on a clean machine with network disabled"
            )
        if not t.local_bytes_not_just_ids:
            f.append(
                f"{t.name}: locally available bytes distinguished from verifiable identifiers alone"
            )
        if not t.rights_cleared_deps:
            f.append(
                f"{t.name}: dependencies rights-cleared, or explicit gap with usable read-only fallback"
            )
        if not t.guest_host_abi_recorded:
            f.append(
                f"{t.name}: guest/source, host ABI and interpreter, and entrypoint recorded with content IDs"
            )
        if not t.two_io_examples:
            f.append(
                f"{t.name}: two known input/output examples verified against the recovered app"
            )
        if not t.documented_action_export:
            f.append(
                f"{t.name}: one documented action performed and resulting data exported without a publisher account"
            )
        if not t.rebuild_path_recorded:
            f.append(
                f"{t.name}: packaged guest run or rebuild from recorded build information, with which path recorded"
            )
        if not t.licenses_recorded:
            f.append(
                f"{t.name}: schema and asset licenses recorded with the recovery bundle"
            )
    return f


def _sound():
    return ArchivedAppOfflineRecoveryGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([ArchivedAppOfflineRecoveryGuardSlice("s2")])
    print("archived_app_offline_recovery_guard self-check OK")


if __name__ == "__main__":
    _self_check()
