#!/usr/bin/env python3
"""GitHub backup plan coverage guard (code#24149).

Every fleet repo must appear in plan.json (or carry an explicit
exclusion) before rehost/R2 drivers run; a mirror on disk without a
plan entry is a silent coverage gap. Pure policy core.
"""
from __future__ import annotations
from dataclasses import dataclass

FLEET_REPOS = ("developing-today/code", "developing-today/fleet",
               "developing-today-forks/opencode",
               "developing-today-forks/openchamber")

@dataclass(frozen=True)
class Plan:
    entries: frozenset
    exclusions: frozenset
    mirrors: frozenset
    plan_age_days: float | None

def evaluate(p: Plan) -> list[str]:
    f = []
    for repo in FLEET_REPOS:
        if repo not in p.entries and repo not in p.exclusions:
            f.append(f"fleet-repo-missing-from-plan:{repo}")
        if repo in p.mirrors and repo not in p.entries and repo not in p.exclusions:
            f.append(f"mirror-without-plan-entry:{repo}")
        if repo in p.entries and repo in p.exclusions:
            f.append(f"repo-both-planned-and-excluded:{repo}")
    if p.plan_age_days is None:
        f.append("plan-age-unknown")
    elif p.plan_age_days > 7:
        f.append("plan-stale")
    return f

def _self_check() -> None:
    ok = Plan(frozenset(FLEET_REPOS), frozenset(), frozenset(FLEET_REPOS), 1.0)
    assert evaluate(ok) == []
    bad = Plan(frozenset(FLEET_REPOS[:3]), frozenset(), frozenset(FLEET_REPOS), 1.0)
    assert any("openchamber" in x for x in evaluate(bad))
    print("github_backup_plan_coverage_guard self-check ok")

if __name__ == "__main__":
    _self_check()
