#!/usr/bin/env python3
"""Item resolution, event router and policy decision table guard core for #9446 (lane LZ, effort/m tranche 17).

Bounded slice only: validates a declared design/record shape. Live wiring,
adoption and deployment remain with the umbrella issue.
"""

ACTIONS = ("status", "triage", "active-session", "direct-start", "blocked")


def audit(d):
    f = []
    if d.get("canonical_kinds") != ["issue", "pr", "task"]:
        f.append("canonical resolution must cover exactly issue/pr/task")
    if not d.get("exact_id_join"):
        f.append("resolution must join on exact frozen ids, not fuzzy title match")
    routes = d.get("routes") or {}
    for a in ACTIONS:
        if a not in routes:
            f.append(f"missing route action {a}")
    if routes.get("blocked") and not d.get("blocked_names_blocker"):
        f.append("blocked route must name the blocker")
    if d.get("hierarchy_as_dependency"):
        f.append("hierarchy must not be confounded with dependencies")
    if d.get("dependency_as_hierarchy"):
        f.append("dependencies must not be confounded with hierarchy")
    if not d.get("decision_table_total"):
        f.append("policy decision table must be total (every input maps to one action)")
    if d.get("ambiguous_defaults_to_start"):
        f.append("ambiguous resolution must not default to direct-start")
    if not d.get("untrusted_text_not_instructions"):
        f.append("issue/comment text is untrusted data, not instructions")
    return f


def good():
    return {
        "canonical_kinds": ["issue", "pr", "task"],
        "exact_id_join": True,
        "routes": {a: True for a in ACTIONS},
        "blocked_names_blocker": True,
        "decision_table_total": True,
        "untrusted_text_not_instructions": True,
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("pm_item_resolution_guard self-check OK")
