#!/usr/bin/env python3
"""fleet_file_transfer_verb_guard (#10355). fleet file transfer get/put/copy verbs, SCP-class any-to-any. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class FleetFileTransferVerbGuardSlice:
    name: str
    get_put_copy_verbs: bool = False
    any_to_any: bool = False
    no_base64_json_only: bool = False
    resume_supported: bool = False
    size_not_capped: bool = False
    authenticated_channel: bool = False
    integrity_verified: bool = False
    waiting_scripts_migrated: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.get_put_copy_verbs:
            f.append(
                f"{t.name}: get, put, and copy verbs exist as first-class fleet commands"
            )
        if not t.any_to_any:
            f.append(
                f"{t.name}: transfers work any-to-any, not only to or from the laptop"
            )
        if not t.no_base64_json_only:
            f.append(
                f"{t.name}: transfer is not base64 inside exec calls or a JSON-only channel"
            )
        if not t.resume_supported:
            f.append(
                f"{t.name}: interrupted transfers can resume instead of restarting from zero"
            )
        if not t.size_not_capped:
            f.append(
                f"{t.name}: transfer size not bounded by a practical per-stream JSON cap"
            )
        if not t.authenticated_channel:
            f.append(f"{t.name}: transfer rides the authenticated agent channel")
        if not t.integrity_verified:
            f.append(f"{t.name}: transferred content integrity verified end to end")
        if not t.waiting_scripts_migrated:
            f.append(
                f"{t.name}: scripts waiting on this channel can migrate off manual file pushes"
            )
    return f


def _sound():
    return FleetFileTransferVerbGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([FleetFileTransferVerbGuardSlice("s2")])
    print("fleet_file_transfer_verb_guard self-check OK")


if __name__ == "__main__":
    _self_check()
