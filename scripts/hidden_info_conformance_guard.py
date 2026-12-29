#!/usr/bin/env python3
"""Hidden-information conformance guard (#21455).

Suite games exercise per-viewer projections (no opponent
secrets leak), commit-reveal for dice/placements, post-hand
reveal journals, verifiable shuffle optional/host-gated.
Pure decision core; live wiring stays with umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

GAMES = (
    "poker",
    "hearts",
    "spades",
    "bridge",
    "uno",
    "solitaire",
    "hanabi",
    "codenames",
    "battleship",
    "liars-dice",
)


@dataclass(frozen=True)
class HiddenGame:
    game: str
    per_viewer_projection: bool = False
    leak_tested: bool = False
    commit_reveal: bool = False
    reveal_journal: bool = False
    shuffle_host_gated: bool = True
    seats_min: int = 0
    seats_max: int = 0


def validate(items) -> list:
    f = []
    seen = set()
    for g in items:
        if g.game not in GAMES:
            f.append(f"{g.game}: not in hidden-information suite")
        if g.game in seen:
            f.append(f"{g.game}: duplicate suite entry")
        seen.add(g.game)
        if not g.per_viewer_projection:
            f.append(f"{g.game}: per-viewer projection required")
        if not g.leak_tested:
            f.append(f"{g.game}: opponent-secret leak test required")
        if not g.commit_reveal:
            f.append(
                f"{g.game}: commit-reveal for hidden randomness/placements required"
            )
        if not g.reveal_journal:
            f.append(f"{g.game}: post-hand reveal journal required")
        if not g.shuffle_host_gated:
            f.append(
                f"{g.game}: verifiable shuffle is optional host capability, must be gated"
            )
        if g.seats_min < 1 or g.seats_max < g.seats_min:
            f.append(f"{g.game}: seat range must be declared and sane")
    return f


def _sound():
    return HiddenGame("battleship", True, True, True, True, True, 2, 2)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([HiddenGame("poker")])
    print("hidden_info_conformance_guard self-check OK")


if __name__ == "__main__":
    _self_check()
