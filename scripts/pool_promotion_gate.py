#!/usr/bin/env python3
"""Pool seat-promotion evidence gate (code#1672 slice).

Pure core of the flag protocol: a leaderboard gap (AA score, cost,
TTFT) is a hypothesis, never a config change.  Promotion earns its
way only through the #1342 controlled test -- >=3 tasks per arm for
a directional read, >=6 per arm for a recommendation -- with fresh
quota reads for both windows, because promoting a tail seat spends
its reserve window earlier.  Fleet-measured samples outrank AA when
they exist; with ~0 measured samples the AA numbers stay labelled
as external evidence.
"""

from __future__ import annotations

from dataclasses import dataclass

DIRECTIONAL_MIN = 3
RECOMMEND_MIN = 6


@dataclass(frozen=True)
class Seat:
    name: str
    aa_score: float
    cost_per_task: float
    ttft_seconds: float
    fleet_samples: int = 0


@dataclass(frozen=True)
class ControlledTest:
    candidate_tasks: int
    incumbent_tasks: int
    candidate_completed: int
    incumbent_completed: int
    quota_reads_fresh: bool = False


def assess(
    incumbent: Seat, candidate: Seat, test: ControlledTest | None = None
) -> dict:
    gap = {
        "aa_delta": candidate.aa_score - incumbent.aa_score,
        "cost_ratio": (
            incumbent.cost_per_task / candidate.cost_per_task
            if candidate.cost_per_task
            else None
        ),
        "ttft_delta": incumbent.ttft_seconds - candidate.ttft_seconds,
        "evidence": (
            "fleet-measured"
            if min(incumbent.fleet_samples, candidate.fleet_samples) > 0
            else "external-leaderboard-only"
        ),
    }
    if test is None:
        return {
            "verdict": "hypothesis-only",
            "gap": gap,
            "reason": "no controlled test; leaderboard gap cannot promote",
        }
    per_arm = min(test.candidate_tasks, test.incumbent_tasks)
    if per_arm < DIRECTIONAL_MIN:
        return {
            "verdict": "hypothesis-only",
            "gap": gap,
            "reason": f"batch too thin: {per_arm}/arm < {DIRECTIONAL_MIN}",
        }
    if not test.quota_reads_fresh:
        return {
            "verdict": "blocked-stale-quota",
            "gap": gap,
            "reason": "promotion spends the candidate window earlier; "
            "fresh quota reads for both windows required",
        }
    cand_rate = test.candidate_completed / test.candidate_tasks
    inc_rate = test.incumbent_completed / test.incumbent_tasks
    if per_arm < RECOMMEND_MIN:
        return {
            "verdict": "directional",
            "gap": gap,
            "candidate_rate": cand_rate,
            "incumbent_rate": inc_rate,
            "reason": f"{per_arm}/arm supports a read, not a config change",
        }
    if cand_rate >= inc_rate and candidate.cost_per_task < incumbent.cost_per_task:
        return {
            "verdict": "promote",
            "gap": gap,
            "candidate_rate": cand_rate,
            "incumbent_rate": inc_rate,
            "reason": "controlled test passed at recommendation size",
        }
    return {
        "verdict": "retire-flag",
        "gap": gap,
        "candidate_rate": cand_rate,
        "incumbent_rate": inc_rate,
        "reason": "controlled test did not support promotion",
    }
