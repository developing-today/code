#!/usr/bin/env python3
"""Starter matrix gap guard (#21553).

32-game matrix: each gap game declares input-timing class
(turn-based/DAS-ARR/pointer/lockstep), catalogue row, web+
stdio adapters, conformance tests; real-time games need
lockstep determinism proof. Pure core; umbrella owns live.
"""

from __future__ import annotations
from dataclasses import dataclass

GAMES = (
    "go",
    "othello",
    "connect-4",
    "mancala",
    "backgammon",
    "yahtzee",
    "farkle",
    "craps",
    "tetris",
    "breakout",
    "pong",
    "lightcycles",
)
TIMING = {
    "tetris": "das-arr",
    "breakout": "pointer",
    "pong": "lockstep",
    "lightcycles": "lockstep",
}


@dataclass(frozen=True)
class MatrixGame:
    game: str
    timing_class: str = "turn-based"
    catalogue_row: bool = False
    web_adapter: bool = False
    stdio_adapter: bool = False
    conformance_tested: bool = False
    lockstep_proven: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for g in items:
        if g.game not in GAMES:
            f.append(f"{g.game}: not in starter gap matrix")
        if g.game in seen:
            f.append(f"{g.game}: duplicate matrix entry")
        seen.add(g.game)
        want = TIMING.get(g.game, "turn-based")
        if g.timing_class != want:
            f.append(f"{g.game}: timing class must be {want}, not {g.timing_class}")
        if not g.catalogue_row:
            f.append(f"{g.game}: catalogue row required")
        if not g.web_adapter:
            f.append(f"{g.game}: web adapter required")
        if not g.stdio_adapter:
            f.append(f"{g.game}: stdio adapter required")
        if not g.conformance_tested:
            f.append(f"{g.game}: conformance tests required")
        if want == "lockstep" and not g.lockstep_proven:
            f.append(f"{g.game}: real-time lockstep determinism must be proven")
    return f


def _sound():
    return MatrixGame("tetris", "das-arr", True, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([MatrixGame("pong")])
    print("starter_matrix_gap_guard self-check OK")


if __name__ == "__main__":
    _self_check()
