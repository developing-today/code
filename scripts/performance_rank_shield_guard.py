#!/usr/bin/env python3
"""performance_rank_shield_guard (#21481). Performance Rank shields: static ceilings measured before connect/render, petname-trust-tiered safety shields, auto-degrade/substitute fallbacks, minimum rank threshold local. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class PerformanceRankShieldGuardSlice:
    name: str
    measured_static: bool = False
    ceilings_explicit: bool = False
    trust_tiered: bool = False
    auto_degrade: bool = False
    fallback_substitute: bool = False
    local_threshold: bool = False
    worst_metric_wins: bool = False
    no_render_before_check: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.measured_static:
            f.append(f"{t.name}: rank measured statically before connect")
        if not t.ceilings_explicit:
            f.append(f"{t.name}: explicit rank ceilings required")
        if not t.trust_tiered:
            f.append(f"{t.name}: shields tiered by petname trust")
        if not t.auto_degrade:
            f.append(f"{t.name}: heavy peers auto-degraded")
        if not t.fallback_substitute:
            f.append(f"{t.name}: fallback substitution for untrusted/heavy")
        if not t.local_threshold:
            f.append(f"{t.name}: minimum rank threshold is local choice")
        if not t.worst_metric_wins:
            f.append(f"{t.name}: worst metric decides rank")
        if not t.no_render_before_check:
            f.append(f"{t.name}: no render before shield check")
    return f


def _sound():
    return PerformanceRankShieldGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([PerformanceRankShieldGuardSlice("s2")])
    print("performance_rank_shield_guard self-check OK")


if __name__ == "__main__":
    _self_check()
