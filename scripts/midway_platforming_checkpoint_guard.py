#!/usr/bin/env python3
"""Midway 5/8 platforming checkpoint guard (#23602).

Each of the eight console-platforming games is an independent
playable slice: checkpoints, collectibles and region transitions
tracked separately, a complete route plus checkpoint reload per
game, deterministic replay, edge-case test from the brief,
manifest/Games registration, touch controls, 360px verification.
Pure decision core; the games stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class GameSlice:
    game_id: str
    checkpoints_collectibles_regions_separate: bool = True
    complete_route_recorded: bool = True
    checkpoint_reload_verified: bool = True
    deterministic_replay: bool = True
    brief_edge_case_tested: bool = True
    manifest_and_games_registered: bool = True
    touch_controls_and_360px_verified: bool = True
    multiplayer_label_accurate: bool = True


def validate(items) -> list:
    findings = []
    for it in items:
        if it.checkpoints_collectibles_regions_separate is not True:
            findings.append(
                f"{it.game_id}: checkpoints, collectibles and region transitions are tracked separately"
            )
        if it.complete_route_recorded is not True:
            findings.append(f"{it.game_id}: a complete route is supplied for the game")
        if it.checkpoint_reload_verified is not True:
            findings.append(
                f"{it.game_id}: checkpoint reload is verified, preserving world state"
            )
        if it.deterministic_replay is not True:
            findings.append(f"{it.game_id}: a deterministic replay is provided")
        if it.brief_edge_case_tested is not True:
            findings.append(f"{it.game_id}: the edge case in the brief has a test")
        if it.manifest_and_games_registered is not True:
            findings.append(f"{it.game_id}: manifest and Games entry are registered")
        if it.touch_controls_and_360px_verified is not True:
            findings.append(
                f"{it.game_id}: touch controls ship and play is verified at 360 px"
            )
        if it.multiplayer_label_accurate is not True:
            findings.append(
                f"{it.game_id}: hotseat/paired/online support is labelled accurately"
            )
    return findings


def _self_check() -> None:
    assert validate([GameSlice("x1")]) == []
    assert validate([GameSlice("x2", checkpoints_collectibles_regions_separate=False)])
    print("midway_platforming_checkpoint_guard self-check ok")


if __name__ == "__main__":
    _self_check()
