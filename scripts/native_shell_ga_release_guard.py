#!/usr/bin/env python3
"""native_shell_ga_release_guard (#12819). shells v2 slice 3 native GA packaging, distribution, and release gate. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class NativeShellGaReleaseGuardSlice:
    name: str
    installable_per_target: bool = False
    fleet_release_channels: bool = False
    conformance_blocks_release: bool = False
    behavioral_checks_block: bool = False
    ga_bar_ruling_applied: bool = False
    slice_deps_named: bool = False
    evidence_recorded: bool = False
    gaps_filed_linked: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.installable_per_target:
            f.append(
                f"{t.name}: installable artifacts produced per native target platform"
            )
        if not t.fleet_release_channels:
            f.append(
                f"{t.name}: artifacts built and released through the fleet normal channels"
            )
        if not t.conformance_blocks_release:
            f.append(
                f"{t.name}: conformance suite runs in the release path and blocks release on failure"
            )
        if not t.behavioral_checks_block:
            f.append(
                f"{t.name}: behavioral completion checks run in the release path and block release on failure"
            )
        if not t.ga_bar_ruling_applied:
            f.append(
                f"{t.name}: GA support bar applied as ruled on the parent issue, not invented locally"
            )
        if not t.slice_deps_named:
            f.append(
                f"{t.name}: blocking slice dependencies named, not silently dropped from scope"
            )
        if not t.evidence_recorded:
            f.append(
                f"{t.name}: verification evidence recorded on the issue naming what was checked"
            )
        if not t.gaps_filed_linked:
            f.append(
                f"{t.name}: follow-on gaps filed as their own issues and linked from this issue"
            )
    return f


def _sound():
    return NativeShellGaReleaseGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([NativeShellGaReleaseGuardSlice("s2")])
    print("native_shell_ga_release_guard self-check OK")


if __name__ == "__main__":
    _self_check()
