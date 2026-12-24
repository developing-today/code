#!/usr/bin/env python3
"""Meta-reviewer scoring core (developing-today/code#1340 slice).

Pure core for grading the reviewers: per-pool / per-effort outcome rates
(completion, stall, rework, cost per merged PR), the steward change-ledger
audit (every change has an event, every event a measured outcome,
predictions scored against actuals), and the effort-value check (max effort
buying nothing over high). Live telemetry ingestion and the daily job
remain on #1340 / #16904.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class RunOutcome:
    pool: str
    effort: str
    landed: bool
    stalled: bool
    rework: bool  # reopened issue / follow-up fix
    cost_usd: float
    wall_seconds: float


@dataclass(frozen=True)
class StewardChange:
    change_id: str
    has_event: bool
    measured_outcome: float | None
    predicted_outcome: float | None


def grade(runs: list[RunOutcome], key: str) -> dict[str, dict[str, float]]:
    """Outcome rates grouped by 'pool' or 'effort'. Empty groups omitted;
    cost_per_landed is inf-free: 0.0 when nothing landed, with landed=0
    visible so the reader is not misled."""
    if key not in ("pool", "effort"):
        raise ValueError(f"grade key must be pool or effort, got {key!r}")
    groups: dict[str, list[RunOutcome]] = {}
    for run in runs:
        groups.setdefault(getattr(run, key), []).append(run)
    out: dict[str, dict[str, float]] = {}
    for name, group in sorted(groups.items()):
        n = len(group)
        landed = sum(1 for r in group if r.landed)
        out[name] = {
            "runs": float(n),
            "landed": float(landed),
            "completion_rate": landed / n,
            "stall_rate": sum(1 for r in group if r.stalled) / n,
            "rework_rate": sum(1 for r in group if r.rework) / n,
            "cost_per_landed_usd": (sum(r.cost_usd for r in group) / landed)
            if landed
            else 0.0,
            "mean_wall_seconds": sum(r.wall_seconds for r in group) / n,
        }
    return out


def ledger_audit(
    changes: list[StewardChange], tolerance: float = 0.25
) -> dict[str, list[str]]:
    """Flag steward changes that break the learning loop."""
    findings: dict[str, list[str]] = {}
    for change in changes:
        flags: list[str] = []
        if not change.has_event:
            flags.append("change has no ledger event")
        if change.measured_outcome is None:
            flags.append("no measured outcome recorded")
        elif change.predicted_outcome is not None:
            predicted = change.predicted_outcome
            actual = change.measured_outcome
            scale = max(abs(predicted), 1e-9)
            if abs(actual - predicted) / scale > tolerance:
                flags.append(
                    f"prediction missed: predicted {predicted}, actual {actual} "
                    f"(>{tolerance:.0%} off)"
                )
            if (predicted > 0) != (actual > 0) and actual != 0:
                flags.append("outcome went the opposite direction from prediction")
        if flags:
            findings[change.change_id] = flags
    return findings


def effort_value_flags(runs: list[RunOutcome], epsilon: float = 0.02) -> list[str]:
    """Name effort levels buying nothing over the next level down."""
    order = ["low", "medium", "high", "max"]
    grades = grade(runs, "effort")
    flags: list[str] = []
    present = [level for level in order if level in grades]
    for lower, higher in zip(present, present[1:]):
        gain = grades[higher]["completion_rate"] - grades[lower]["completion_rate"]
        if (
            gain <= epsilon
            and grades[higher]["cost_per_landed_usd"]
            > grades[lower]["cost_per_landed_usd"]
        ):
            flags.append(
                f"effort {higher} buys nothing over {lower}: completion "
                f"{grades[lower]['completion_rate']:.2f} -> "
                f"{grades[higher]['completion_rate']:.2f} at higher cost per landed"
            )
    return flags
