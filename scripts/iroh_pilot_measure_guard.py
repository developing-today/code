#!/usr/bin/env python3
"""iroh_pilot_measure_guard (#14718). iroh pilot measured against baseline: one seat class, one host, registry NodeId, direct-path/setup/warm-latency/failure-class measures, relay recorded, verdict on numbers. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class IrohPilotMeasureGuardSlice:
    name: str
    one_seat_class: bool = False
    one_host: bool = False
    nodeid_in_registry: bool = False
    version_pinned: bool = False
    four_measures: bool = False
    baseline_named: bool = False
    relay_recorded: bool = False
    verdict_on_numbers: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.one_seat_class:
            f.append(f"{t.name}: pilot limited to one non-Muse seat class")
        if not t.one_host:
            f.append(f"{t.name}: pilot limited to one named host")
        if not t.nodeid_in_registry:
            f.append(
                f"{t.name}: NodeId recorded as registry offer bound to host identity, not local config only"
            )
        if not t.version_pinned:
            f.append(f"{t.name}: iroh version pinned behind fleet transport trait")
        if not t.four_measures:
            f.append(
                f"{t.name}: direct-path rate, setup p50/p99, warm latency, failure classes all measured"
            )
        if not t.baseline_named:
            f.append(f"{t.name}: measures compared against the named baseline")
        if not t.relay_recorded:
            f.append(f"{t.name}: relay use recorded when bootstrap fallback is used")
        if not t.verdict_on_numbers:
            f.append(
                f"{t.name}: pass/fail/extend verdict decided on the pre-registered numbers"
            )
    return f


def _sound():
    return IrohPilotMeasureGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([IrohPilotMeasureGuardSlice("s2")])
    print("iroh_pilot_measure_guard self-check OK")


if __name__ == "__main__":
    _self_check()
