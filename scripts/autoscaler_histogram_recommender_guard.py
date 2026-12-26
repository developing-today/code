#!/usr/bin/env python3
"""Autoscaler histogram recommender guard (#25889).

Autopilot-style prototype: 5-minute usage histogram buckets,
asymmetric exponential decay (CPU half-life 12h, memory 48h),
trailing-maximum hysteresis, and parallel (decay, margin) model
selection by argmin slack — never recommending memory below the
trailing maximum, which is how slack minimization triggers OOM
kills. Pure core; the live autoscaler stays with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass

BUCKET_MINUTES = 5
CPU_HALF_LIFE_H = 12.0
MEM_HALF_LIFE_H = 48.0
MAX_SLACK_RATIO = 2.0  # recommendation above 2x trailing max is waste
MAX_MARGIN = 0.5


@dataclass(frozen=True)
class ModelCandidate:
    decay: float
    margin: float
    slack: float
    oom_risk: bool = False


@dataclass(frozen=True)
class Recommendation:
    workload: str
    bucket_minutes: int = BUCKET_MINUTES
    cpu_half_life_h: float = CPU_HALF_LIFE_H
    mem_half_life_h: float = MEM_HALF_LIFE_H
    trailing_max_cpu: float = 800.0
    trailing_max_mem: float = 1024.0
    cpu_p95: float = 600.0
    recommended_cpu: float = 880.0
    recommended_mem: float = 1126.0
    previous_mem: float = 1024.0
    margin: float = 0.1
    models: tuple = (ModelCandidate(0.5, 0.1, 0.12), ModelCandidate(0.25, 0.2, 0.30))
    chosen_slack: float = 0.12
    hysteresis: bool = True
    oom_kills_in_window: int = 0


def decay_weight(age_h: float, half_life_h: float) -> float:
    """Exponential decay: weight halves every half-life."""
    if half_life_h <= 0:
        raise ValueError("half-life must be positive")
    return 0.5 ** (age_h / half_life_h)


def decayed_peak(samples, half_life_h: float) -> float:
    """Trailing maximum with decay: max over (age_h, value) samples
    of value * decay_weight(age). Recent peaks dominate; old peaks
    fade instead of pinning the recommendation forever."""
    return max(
        (value * decay_weight(age, half_life_h) for age, value in samples), default=0.0
    )


def choose_model(models):
    """Argmin slack among candidates with no OOM risk; None if
    every candidate risks OOM (refuse rather than minimize)."""
    safe = [m for m in models if not m.oom_risk]
    if not safe:
        return None
    return min(safe, key=lambda m: m.slack)


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.workload}:"
        if it.bucket_minutes != BUCKET_MINUTES:
            f.append(f"{p} histogram bucket {it.bucket_minutes}m != {BUCKET_MINUTES}m")
        if (
            it.cpu_half_life_h != CPU_HALF_LIFE_H
            or it.mem_half_life_h != MEM_HALF_LIFE_H
        ):
            f.append(
                f"{p} half-lives must be asymmetric CPU "
                f"{CPU_HALF_LIFE_H}h / memory {MEM_HALF_LIFE_H}h, "
                f"got {it.cpu_half_life_h}h/{it.mem_half_life_h}h"
            )
        if it.recommended_mem < it.trailing_max_mem:
            f.append(
                f"{p} recommended memory {it.recommended_mem} below "
                f"trailing maximum {it.trailing_max_mem} (OOM risk)"
            )
        if it.recommended_cpu < it.cpu_p95:
            f.append(f"{p} recommended CPU {it.recommended_cpu} below p95 {it.cpu_p95}")
        if (
            it.trailing_max_mem > 0
            and it.recommended_mem > MAX_SLACK_RATIO * it.trailing_max_mem
        ):
            f.append(
                f"{p} recommended memory more than "
                f"{MAX_SLACK_RATIO}x trailing maximum (slack not "
                f"minimized)"
            )
        if not 0 <= it.margin <= MAX_MARGIN:
            f.append(f"{p} margin {it.margin} outside 0..{MAX_MARGIN}")
        if len(it.models) < 2:
            f.append(
                f"{p} parallel model selection needs at least 2 "
                f"(decay, margin) candidates"
            )
        else:
            best = choose_model(it.models)
            if best is None:
                f.append(f"{p} every model candidate carries OOM risk")
            elif abs(it.chosen_slack - best.slack) > 1e-9:
                f.append(
                    f"{p} chosen slack {it.chosen_slack} is not the argmin {best.slack}"
                )
        if not it.hysteresis:
            f.append(f"{p} trailing-maximum hysteresis disabled")
        if it.oom_kills_in_window > 0 and it.recommended_mem <= it.previous_mem:
            f.append(f"{p} OOM kills in window but memory recommendation not raised")
    return f


def self_check() -> None:
    good = Recommendation("svc")
    assert validate([good]) == [], validate([good])
    assert decay_weight(12.0, 12.0) == 0.5
    assert decayed_peak([(0.0, 100.0), (48.0, 160.0)], 48.0) == 100.0
    bad = Recommendation("svc", recommended_mem=512.0)
    assert validate([bad]), "below-trailing-max must be flagged"


if __name__ == "__main__":
    self_check()
    print("autoscaler_histogram_recommender_guard: ok")
