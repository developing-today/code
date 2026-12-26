#!/usr/bin/env python3
"""midway_arcade_timing_guard (#23598). Arcade timing/momentum slice: bounded integer physics, manual step, fixed input tape equal at two render rates, late-input penalty proven, catalogue + web/stdio adapters present. Pure decision core; game wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class MidwayArcadeTimingSlice:
    name: str
    bounded_integer_physics: bool = False
    manual_step: bool = False
    input_tape_tested: bool = False
    tape_equal_across_rates: bool = False
    late_input_penalty_tested: bool = False
    catalogue_row: bool = False
    web_adapter: bool = False
    stdio_adapter: bool = False
    render_rates: tuple = ("60", "30")


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.bounded_integer_physics:
            f.append(f"{t.name}: bounded integer physics required (no float drift)")
        if not t.manual_step:
            f.append(f"{t.name}: manual step required")
        if not t.input_tape_tested:
            f.append(f"{t.name}: fixed input tape test required")
        if not t.tape_equal_across_rates:
            f.append(f"{t.name}: tape result must match across render rates")
        if not t.late_input_penalty_tested:
            f.append(f"{t.name}: late-input penalty (missed bonus/cost) must be proven")
        if not t.catalogue_row:
            f.append(f"{t.name}: catalogue row required")
        if not t.web_adapter:
            f.append(f"{t.name}: web adapter required")
        if not t.stdio_adapter:
            f.append(f"{t.name}: stdio adapter required")
        if len(set(t.render_rates)) < 2:
            f.append(f"{t.name}: at least two distinct render_rates required")
    return f


def _sound():
    return MidwayArcadeTimingSlice("g1", True, True, True, True, True, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([MidwayArcadeTimingSlice("g2")])
    print("midway_arcade_timing_guard self-check OK")


if __name__ == "__main__":
    _self_check()
