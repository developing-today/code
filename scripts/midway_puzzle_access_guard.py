#!/usr/bin/env python3
"""midway_puzzle_access_guard (#23603). Puzzle/accessible slice: keyboard + labelled touch, undo restores full state, non-colour cue, authored level proven solvable, muted completion path, catalogue + adapters. Pure decision core; game wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class MidwayPuzzleAccessSlice:
    name: str
    keyboard_input: bool = False
    labelled_touch: bool = False
    undo_restores_state: bool = False
    non_colour_cue: bool = False
    level_solvable_proven: bool = False
    muted_path: bool = False
    catalogue_row: bool = False
    web_adapter: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.keyboard_input:
            f.append(f"{t.name}: keyboard input required")
        if not t.labelled_touch:
            f.append(f"{t.name}: labelled touch input required")
        if not t.undo_restores_state:
            f.append(f"{t.name}: undo must restore full prior state")
        if not t.non_colour_cue:
            f.append(f"{t.name}: non-colour cue required")
        if not t.level_solvable_proven:
            f.append(f"{t.name}: each authored level needs a proven legal solution")
        if not t.muted_path:
            f.append(f"{t.name}: muted/visual completion path required")
        if not t.catalogue_row:
            f.append(f"{t.name}: catalogue row required")
        if not t.web_adapter:
            f.append(f"{t.name}: web adapter required")
    return f


def _sound():
    return MidwayPuzzleAccessSlice("g1", True, True, True, True, True, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([MidwayPuzzleAccessSlice("g2")])
    print("midway_puzzle_access_guard self-check OK")


if __name__ == "__main__":
    _self_check()
