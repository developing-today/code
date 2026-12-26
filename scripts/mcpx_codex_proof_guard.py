#!/usr/bin/env python3
"""Guard for the mcpx Codex-connector runtime proof (code#26822).

Direct bridge calls do not satisfy the end-to-end acceptance: the call
must go through the active mcpx route to a connected Codex app, with
OAuth remaining on the Codex side, and evidence that distinguishes it
from a direct bridge call. If the login/app connection is absent, the
single interactive-login hands action is recorded and acceptance is
not claimed.
"""

from __future__ import annotations


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("relationship_to_253_preserved") is not True:
        findings.append("#253 complementary relationship not preserved")
    if not record.get("login_present"):
        if not record.get("hands_action_recorded"):
            findings.append(
                "missing login/app connection without recorded hands action"
            )
        if record.get("acceptance_claimed"):
            findings.append(
                "end-to-end acceptance claimed without login/app connection"
            )
        return findings
    if record.get("config_active_on_target") is not True:
        findings.append("mcpx upstream configuration not confirmed active on target")
    if record.get("call_route") != "mcpx":
        findings.append(
            "proof call not made through mcpx (direct bridge does not count)"
        )
    if not record.get("call_succeeded"):
        findings.append("no successful call to a connected Codex app through mcpx")
    if record.get("oauth_on_codex_side") is not True:
        findings.append("OAuth not verified to remain on the Codex side")
    if not record.get("evidence_distinguishes_route"):
        findings.append(
            "evidence does not distinguish mcpx route from direct bridge call"
        )
    if record.get("acceptance_claimed") and findings:
        findings.append("acceptance claimed with proof incomplete")
    return findings


def _self_check() -> None:
    parked = {
        "relationship_to_253_preserved": True,
        "login_present": False,
        "hands_action_recorded": True,
    }
    assert evaluate(parked) == []
    good = {
        "relationship_to_253_preserved": True,
        "login_present": True,
        "config_active_on_target": True,
        "call_route": "mcpx",
        "call_succeeded": True,
        "oauth_on_codex_side": True,
        "evidence_distinguishes_route": True,
        "acceptance_claimed": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("mcpx_codex_proof_guard self-check OK")


if __name__ == "__main__":
    _self_check()
