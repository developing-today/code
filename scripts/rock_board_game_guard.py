#!/usr/bin/env python3
"""rock_board_game_guard (#14862). Rock checkers/chess slice: both games, deliberately weak AI (no engine/deep search), all three terminal modes, id-network multiplayer, beginner-beatable evidence. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class RockBoardGameGuardSlice:
    name: str
    checkers_present: bool = False
    chess_present: bool = False
    weak_ai_lookup: bool = False
    no_engine: bool = False
    three_terminal_modes: bool = False
    multiplayer_topologies: bool = False
    beginner_beatable: bool = False
    shared_harness: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.checkers_present:
            f.append(f"{t.name}: checkers simulator required")
        if not t.chess_present:
            f.append(f"{t.name}: chess simulator required")
        if not t.weak_ai_lookup:
            f.append(
                f"{t.name}: AI must be lookup/simple algorithmic (deliberately weak)"
            )
        if not t.no_engine:
            f.append(f"{t.name}: no chess/checkers engine or deep search allowed")
        if not t.three_terminal_modes:
            f.append(
                f"{t.name}: all three terminal modes required incl. low-write text"
            )
        if not t.multiplayer_topologies:
            f.append(f"{t.name}: id-network multiplayer topologies required")
        if not t.beginner_beatable:
            f.append(f"{t.name}: beginner-beatable evidence required")
        if not t.shared_harness:
            f.append(f"{t.name}: must reuse terminal harness, not fork it")
    return f


def _sound():
    return RockBoardGameGuardSlice("s1", True, True, True, True, True, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([RockBoardGameGuardSlice("s2")])
    print("rock_board_game_guard self-check OK")


if __name__ == "__main__":
    _self_check()
