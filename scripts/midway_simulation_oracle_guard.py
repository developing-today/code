#!/usr/bin/env python3
"""Midway 8/8 simulation oracle guard (#23605).

Large-simulation games start from a scalar reference with a
deterministic state hash; median/p95 tick cost, entity count,
memory and host are measured on Fleet before any fast path is
proposed, and the fast path must agree with the oracle (sampled
all-pairs, full-grid, scan, dense grid) on seeded inputs.
Pure decision core; the games stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class SimSlice:
    game_id: str
    scalar_reference_first: bool = True
    deterministic_state_hash: bool = True
    tick_cost_median_p95_measured: bool = True
    entity_count_memory_host_recorded: bool = True
    fast_path_after_measurement: bool = True
    oracle_agreement_seeded: bool = True
    deterministic_replay: bool = True
    manifest_and_games_registered: bool = True


def validate(items) -> list:
    findings = []
    for it in items:
        if it.scalar_reference_first is not True:
            findings.append(
                f"{it.game_id}: a scalar reference exists before any fast path"
            )
        if it.deterministic_state_hash is not True:
            findings.append(
                f"{it.game_id}: state hash is deterministic for seeded runs"
            )
        if it.tick_cost_median_p95_measured is not True:
            findings.append(
                f"{it.game_id}: median and p95 tick cost are measured on Fleet"
            )
        if it.entity_count_memory_host_recorded is not True:
            findings.append(
                f"{it.game_id}: entity count, memory and host are recorded with the measurement"
            )
        if it.fast_path_after_measurement is not True:
            findings.append(
                f"{it.game_id}: no fast path is proposed before the measurement"
            )
        if it.oracle_agreement_seeded is not True:
            findings.append(
                f"{it.game_id}: fast path agrees with the oracle on seeded inputs"
            )
        if it.deterministic_replay is not True:
            findings.append(f"{it.game_id}: a deterministic replay is provided")
        if it.manifest_and_games_registered is not True:
            findings.append(f"{it.game_id}: manifest and Games entry are registered")
    return findings


def _self_check() -> None:
    assert validate([SimSlice("x1")]) == []
    assert validate([SimSlice("x2", scalar_reference_first=False)])
    print("midway_simulation_oracle_guard self-check ok")


if __name__ == "__main__":
    _self_check()
