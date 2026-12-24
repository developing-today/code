#!/usr/bin/env python3
"""Bedside identity/authorization guard (#9365, BA-W01).

Numeric-priority allow semantics with default deny: the highest
priority rule decides, equal-priority allow+deny denies, editors
cannot elevate policy priority, browser UUID is continuity only and
never authentication, invitations expire and cannot be replayed or
claimed cross-account, and moves never broaden visibility. Pure
stdlib.
"""

from __future__ import annotations


def decide(rules, privileged_override=False):
    """rules: [{effect: allow|deny, priority}]. Returns allow|deny."""
    if privileged_override:
        return "allow"
    if not rules:
        return "deny"
    top = max(r.get("priority", 0) for r in rules)
    effects = {r.get("effect") for r in rules if r.get("priority", 0) == top}
    return "allow" if effects == {"allow"} else "deny"


def check_identity_policy(cfg):
    """cfg flags + invitations [{expired, replayed, cross_account,
    accepted}] + moves [{before, after}] visibility ranks
    private<shared<open. Sorted findings."""
    findings = []
    for k in (
        "default_deny",
        "equal_priority_deny",
        "nonmember_no_inference",
        "logout_clears_caches",
        "unicode_validation",
    ):
        if not cfg.get(k):
            findings.append(f"missing:{k}")
    if cfg.get("browser_uuid_authenticates"):
        findings.append("browser-uuid-authenticates")
    if cfg.get("editor_can_elevate_priority"):
        findings.append("editor-elevates-priority")
    if cfg.get("covert_fingerprinting"):
        findings.append("covert-fingerprinting")
    for inv in cfg.get("invitations", []):
        if inv.get("accepted") and inv.get("expired"):
            findings.append("expired-invitation-accepted")
        if inv.get("accepted") and inv.get("replayed"):
            findings.append("replayed-invitation-accepted")
        if inv.get("accepted") and inv.get("cross_account"):
            findings.append("cross-account-claim-accepted")
    rank = {"private": 0, "shared": 1, "open": 2}
    for mv in cfg.get("moves", []):
        if rank.get(mv.get("after"), 0) > rank.get(mv.get("before"), 0):
            findings.append("move-broadens-visibility")
    return sorted(set(findings))


def _self_check():
    assert decide([]) == "deny"
    assert (
        decide([{"effect": "allow", "priority": 1}, {"effect": "deny", "priority": 1}])
        == "deny"
    )
    assert (
        decide([{"effect": "deny", "priority": 1}, {"effect": "allow", "priority": 2}])
        == "allow"
    )
    ok = {
        k: True
        for k in (
            "default_deny",
            "equal_priority_deny",
            "nonmember_no_inference",
            "logout_clears_caches",
            "unicode_validation",
        )
    }
    assert check_identity_policy(ok) == []
    print("bedside_identity_authorization_guard self-check ok")


if __name__ == "__main__":
    _self_check()
