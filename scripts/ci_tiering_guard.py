#!/usr/bin/env python3
"""Guard core for #5893 (lane LF): CI tiering for adversarial/benchmark suites.

Bounded slice only: validates a declared tiering design. Parent programme
decisions (#5685) are not re-decided here; forks must be recorded explicitly.
"""

TIERS = ("smoke", "scheduled", "soak")


def audit(design):
    f = []
    tiers = design.get("tiers") or {}
    for t in TIERS:
        if t not in tiers:
            f.append(f"missing {t} tier")
    budgets = []
    for t in TIERS:
        spec = tiers.get(t) or {}
        b = spec.get("time_budget_s")
        if not isinstance(b, (int, float)) or b <= 0:
            f.append(f"{t} tier needs a positive time budget")
        else:
            budgets.append(b)
        if not spec.get("environment_guards"):
            f.append(f"{t} tier needs environment guards")
        suites = set(spec.get("suites") or [])
        if t == "smoke" and not suites:
            f.append("smoke tier must name the suites it runs")
    if len(budgets) == 3 and budgets != sorted(budgets):
        f.append("time budgets must increase smoke <= scheduled <= soak")
    if not design.get("shared_machinery"):
        f.append(
            "adversarial and benchmark suites must share one load/measurement machinery"
        )
    if design.get("forks_parent_decision") and not design.get("fork_recorded"):
        f.append("a fork of a parent decision must be recorded explicitly, not silent")
    rec = design.get("decision_record") or {}
    for key in ("chosen_shape", "alternatives_rejected", "invariants"):
        if not rec.get(key):
            f.append(f"decision record missing {key}")
    return f


def good():
    return {
        "tiers": {
            "smoke": {
                "time_budget_s": 300,
                "environment_guards": ["no-network"],
                "suites": ["adversarial-smoke"],
            },
            "scheduled": {
                "time_budget_s": 3600,
                "environment_guards": ["pinned-runner"],
                "suites": ["adversarial", "benchmark"],
            },
            "soak": {
                "time_budget_s": 21600,
                "environment_guards": ["isolated-host"],
                "suites": ["adversarial", "benchmark"],
            },
        },
        "shared_machinery": True,
        "decision_record": {
            "chosen_shape": "three tiers",
            "alternatives_rejected": ["single nightly"],
            "invariants": ["smoke gates merge"],
        },
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("ci_tiering_guard self-check OK")
