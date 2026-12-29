#!/usr/bin/env python3
"""Routing-pilot scoring core (developing-today/code#1191 slice).

Pure core for the Workhorse-first vs Frontier-plan pilot: validate the
A/B/C run records (five measures each, failure mode named on a miss),
render the comparison table the acceptance criteria ask for, and derive
the dispatcher-encodable default rule from the measures. Running the
pilot itself remains gated on #1342 / live pools (#1191).
"""

from __future__ import annotations

from dataclasses import dataclass

ARMS = ("A", "B", "C")  # A/B Workhorse only, C Frontier-plan + Workhorse


@dataclass(frozen=True)
class PilotRun:
    arm: str
    task_ref: str
    landed: bool
    iterations_to_green: int | None
    wall_seconds: float
    pool_burn_usd: float
    quality_note: str
    failure_mode: str = ""


def validate_runs(runs: list[PilotRun]) -> list[str]:
    problems: list[str] = []
    arms = [r.arm for r in runs]
    for arm in ARMS:
        if arms.count(arm) != 1:
            problems.append(
                f"arm {arm} must appear exactly once (found {arms.count(arm)})"
            )
    for run in runs:
        if run.arm not in ARMS:
            problems.append(f"unknown arm: {run.arm!r}")
        if not run.quality_note.strip():
            problems.append(f"arm {run.arm}: quality note is required")
        if run.landed and run.iterations_to_green is None:
            problems.append(f"arm {run.arm}: landed run needs iterations_to_green")
        if not run.landed and not run.failure_mode.strip():
            problems.append(f"arm {run.arm}: failed run must name its failure mode")
        if run.wall_seconds <= 0 or run.pool_burn_usd < 0:
            problems.append(f"arm {run.arm}: wall/burn measures must be positive")
    return problems


def comparison_table(runs: list[PilotRun]) -> str:
    """Markdown table with the five measures, arms in A/B/C order."""
    by_arm = {r.arm: r for r in runs}
    lines = [
        "| arm | landed | iterations | wall (s) | burn (USD) | quality |",
        "|---|---|---|---|---|---|",
    ]
    for arm in ARMS:
        run = by_arm[arm]
        iterations = (
            str(run.iterations_to_green) if run.iterations_to_green is not None else "-"
        )
        lines.append(
            f"| {arm} | {'yes' if run.landed else 'no'} | {iterations} | "
            f"{run.wall_seconds:.0f} | {run.pool_burn_usd:.2f} | {run.quality_note} |"
        )
    return "\n".join(lines)


def recommended_default(runs: list[PilotRun]) -> str:
    """Dispatcher-encodable rule derived from the A/B/C measures."""
    problems = validate_runs(runs)
    if problems:
        raise ValueError("; ".join(problems))
    by_arm = {r.arm: r for r in runs}
    workhorse_landed = by_arm["A"].landed and by_arm["B"].landed
    split = by_arm["C"]
    if workhorse_landed and split.landed:
        workhorse_burn = by_arm["A"].pool_burn_usd + by_arm["B"].pool_burn_usd
        if workhorse_burn <= 2 * split.pool_burn_usd:
            return (
                "Workhorse first always; split only when triage marks "
                "design-risk high; pure Frontier only on evidence the split "
                "also fails."
            )
        return (
            "Split (Frontier plan, Workhorse implement) is cheaper per "
            "landed task here; Workhorse-only when triage marks design-risk low."
        )
    if split.landed and not workhorse_landed:
        return (
            "Split when triage marks design-risk anything above low: "
            "Workhorse-only failed a comparable task "
            f"({by_arm['A'].failure_mode or by_arm['B'].failure_mode}); "
            "pure Frontier only on evidence the split also fails."
        )
    return (
        "No arm landed reliably; keep Workhorse-first and rerun the pilot "
        "on clearer-acceptance tasks before changing dispatcher thresholds."
    )
