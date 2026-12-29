#!/usr/bin/env python3
"""Guard for ruleset protection evidence records (code#12313).

A plan-tier 403 on the rulesets endpoint means state is unreadable,
never "unprotected". Only when rulesets are readable may the two
#8445 rules be applied, preserving bypass actors and classic
protection, with exact pre/post state re-read by API.
"""

from __future__ import annotations

REQUIRED_RULES = {"non_fast_forward", "deletion"}


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if not record.get("repository"):
        findings.append("repository not named")
    if record.get("visibility_changed") or record.get("settings_changed_out_of_scope"):
        findings.append("visibility/settings changed out of scope")
    readable = record.get("rulesets_readable")
    if readable is False:
        if record.get("inferred_unprotected"):
            findings.append("unreadable ruleset state inferred as unprotected")
        if record.get("changes_applied"):
            findings.append("changes applied while rulesets unreadable")
        if not record.get("exact_error_recorded"):
            findings.append("exact plan-tier error not recorded")
        if record.get("issue_closed"):
            findings.append("issue closed while protection unverified")
        return findings
    if readable is not True:
        findings.append("ruleset readability not established")
        return findings
    if not record.get("pre_state_recorded"):
        findings.append("ruleset pre-state not recorded")
    rules = record.get("rulesets") or []
    by_type = {}
    for r in rules:
        for rule in r.get("rules") or []:
            by_type.setdefault(rule, []).append(r)
    for required in sorted(REQUIRED_RULES):
        holders = by_type.get(required) or []
        if not holders:
            findings.append(f"missing {required} ruleset")
            continue
        if not any(r.get("enforcement") == "active" for r in holders):
            findings.append(f"{required} ruleset not active")
        if not any(r.get("target") == "~DEFAULT_BRANCH" for r in holders):
            findings.append(f"{required} ruleset does not target ~DEFAULT_BRANCH")
    if len(
        {id(r) for rs in by_type.values() for r in rs}
    ) < 2 and REQUIRED_RULES <= set(by_type):
        findings.append("non_fast_forward and deletion must be separate rulesets")
    if record.get("bypass_actors_preserved") is not True:
        findings.append("existing bypass actors not preserved")
    if record.get("classic_protection_preserved") is not True:
        findings.append("classic branch protection not preserved")
    if record.get("changes_applied") and not record.get("post_state_reread"):
        findings.append("post-state not re-read by API after changes")
    return findings


def _self_check() -> None:
    blocked = {
        "repository": "developing-today/forum",
        "rulesets_readable": False,
        "exact_error_recorded": True,
    }
    assert evaluate(blocked) == []
    good = {
        "repository": "developing-today/forum",
        "rulesets_readable": True,
        "pre_state_recorded": True,
        "bypass_actors_preserved": True,
        "classic_protection_preserved": True,
        "changes_applied": True,
        "post_state_reread": True,
        "rulesets": [
            {
                "rules": ["non_fast_forward"],
                "enforcement": "active",
                "target": "~DEFAULT_BRANCH",
            },
            {
                "rules": ["deletion"],
                "enforcement": "active",
                "target": "~DEFAULT_BRANCH",
            },
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("ruleset_protection_evidence_guard self-check OK")


if __name__ == "__main__":
    _self_check()
