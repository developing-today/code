#!/usr/bin/env python3
"""Ruleset protection audit (#12291).

A plan-gated rulesets endpoint (HTTP 403, GitHub Pro / public repo) means
protection state is UNKNOWN -- never "unprotected" -- and no settings may be
changed on that evidence. When readable, protection is exactly two separate
active rulesets targeting the default branch: one non_fast_forward, one
deletion, preserving existing bypass actors and classic protection.
"""

from __future__ import annotations

REQUIRED = ("non_fast_forward", "deletion")


def classify_probe(status: int, body: str = "") -> str:
    if status == 200:
        return "readable"
    if status == 403 and ("Pro" in body or "public" in body):
        return "unknown_plan_gate"
    if status == 404:
        return "unknown_not_found"
    return "unknown_error"


def _targets_default(ruleset: dict, default_branch: str) -> bool:
    refs = ((ruleset.get("conditions") or {}).get("ref_name") or {}).get(
        "include"
    ) or []
    return "~DEFAULT_BRANCH" in refs or f"refs/heads/{default_branch}" in refs


def audit(rulesets: list[dict], default_branch: str = "main") -> dict:
    findings, present = [], {}
    for rs in rulesets:
        types = [r.get("type") for r in rs.get("rules") or []]
        hits = [t for t in types if t in REQUIRED]
        if not hits:
            continue
        if len(hits) > 1:
            findings.append("combined_ruleset_must_be_separate")
        if rs.get("enforcement") != "active":
            findings.append(f"not_active:{','.join(hits)}")
            continue
        if not _targets_default(rs, default_branch):
            findings.append(f"wrong_target:{','.join(hits)}")
            continue
        for t in hits:
            present[t] = rs.get("name")
    missing = [t for t in REQUIRED if t not in present]
    return {
        "present": present,
        "missing": missing,
        "findings": findings,
        "protected": not missing and not findings,
    }


def plan_actions(
    probe: str,
    rulesets: list[dict] | None = None,
    default_branch: str = "main",
    bypass_actors: list | None = None,
) -> dict:
    """Never change visibility/settings; unknown probe => no changes at all."""
    if probe != "readable":
        return {
            "action": "none",
            "reason": probe,
            "create": [],
            "recheck": "when rulesets endpoint becomes available",
        }
    result = audit(rulesets or [], default_branch)
    create = [
        {
            "name": f"protect-default-{t}",
            "enforcement": "active",
            "target": "~DEFAULT_BRANCH",
            "rules": [{"type": t}],
            "bypass_actors": list(bypass_actors or []),
            "preserve_classic_protection": True,
        }
        for t in result["missing"]
    ]
    return {
        "action": "create_missing" if create else "none",
        "create": create,
        "audit": result,
    }


def main() -> int:
    assert (
        classify_probe(403, "Upgrade to GitHub Pro or make this repository public")
        == "unknown_plan_gate"
    )
    assert plan_actions("unknown_plan_gate")["create"] == []
    good = [
        {
            "name": "a",
            "enforcement": "active",
            "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"]}},
            "rules": [{"type": "non_fast_forward"}],
        },
        {
            "name": "b",
            "enforcement": "active",
            "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"]}},
            "rules": [{"type": "deletion"}],
        },
    ]
    assert audit(good)["protected"]
    print("ruleset_protection_audit: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
