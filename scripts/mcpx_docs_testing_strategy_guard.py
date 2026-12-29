#!/usr/bin/env python3
"""mcpx docs/testing strategy guard (developing-today/code#1892).

Encodes the joint strategy: CI as short as possible, strong tests at
each lifecycle step, every feature carries at least one integration
test, agents select relevant tests instead of running everything, and
the docs book tracks the same feature set. Pure policy core.
"""

from __future__ import annotations


def audit_strategy(plan: dict) -> list[str]:
    findings: list[str] = []
    budget = plan.get("ci_budget_minutes")
    if not isinstance(budget, (int, float)) or budget <= 0:
        findings.append(
            "ci_budget_minutes must be a positive number (CI as short as possible)"
        )
    elif budget > 15:
        findings.append(
            f"ci_budget_minutes {budget} exceeds the 15-minute short-CI ceiling"
        )
    if plan.get("agent_runs_all_tests"):
        findings.append(
            "agents must select relevant tests, never run the whole suite by default"
        )
    if not plan.get("test_selection"):
        findings.append("declare how relevant tests are selected for a change")
    features = plan.get("features") or []
    if not features:
        findings.append("feature inventory is empty; coverage cannot be audited")
    for feature in features:
        name = feature.get("name", "<unnamed>")
        if not feature.get("integration_tests"):
            findings.append(f"{name}: every feature needs >=1 integration test")
        if not feature.get("lifecycle_steps"):
            findings.append(
                f"{name}: declare lifecycle steps with strong tests at each"
            )
        if not feature.get("docs"):
            findings.append(f"{name}: feature missing from the docs book")
    docs = plan.get("docs") or {}
    if docs.get("book") and not docs.get("agent_markdown"):
        findings.append(
            "docs book must publish agent-readable markdown alongside the site"
        )
    if plan.get("flaky_quarantine_days", 0) > 14:
        findings.append("flaky-test quarantine longer than 14 days hides real failures")
    return findings


def _self_check() -> None:
    good = {
        "ci_budget_minutes": 10,
        "agent_runs_all_tests": False,
        "test_selection": "changed-package + dependents",
        "features": [
            {
                "name": "daemon",
                "integration_tests": ["daemon_e2e"],
                "lifecycle_steps": ["start", "serve", "stop"],
                "docs": "book/daemon.md",
            }
        ],
        "docs": {"book": True, "agent_markdown": True},
        "flaky_quarantine_days": 7,
    }
    assert audit_strategy(good) == [], audit_strategy(good)
    print("mcpx_docs_testing_strategy_guard self-check OK")


if __name__ == "__main__":
    _self_check()
