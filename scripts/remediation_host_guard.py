#!/usr/bin/env python3
"""Production host guard for the #9989 remediation executor (#21729).

The host owns durable RemediationState persistence and execution via an
injected runner; decideRemediation remains the only gate (deploy lock,
caps, cooldowns, breakers) -- the host adds no second gate. Stateful
facets are refused; escalation reads persisted state, never empty state.
"""

from __future__ import annotations

STATEFUL_FACETS = {"pad", "grist", "database"}


def host_tick(facets, state, catalogue, decide):
    """Pure host core. decide(facet, state, catalogue) -> action|None.

    Returns (executions, new_state, findings). Executions are catalogue
    actions only, recorded via recordAttempt semantics in new_state.
    """
    executions, findings = [], []
    attempts = list(state.get("attempts", []))
    for facet in facets:
        name = facet.get("name", "?")
        if facet.get("stateful") or name in STATEFUL_FACETS:
            findings.append(f"{name}: stateful facet refused by host")
            continue
        action = decide(facet, state, catalogue)
        if action is None:
            continue
        if action not in catalogue:
            findings.append(f"{name}: action {action!r} not in catalogue, refused")
            continue
        executions.append({"facet": name, "action": action})
        attempts.append({"facet": name, "action": action, "phase": "attempted"})
    new_state = dict(
        state,
        attempts=attempts,
        phase="attempted" if executions else state.get("phase", "detected"),
    )
    return executions, new_state, findings


def validate_host(host):
    findings = []
    if not host.get("persists_state_durably"):
        findings.append("RemediationState must persist durably and reload on tick")
    if not host.get("loads_state_on_tick"):
        findings.append("host must load persisted state on tick")
    if not host.get("injected_runner"):
        findings.append("catalogue actions execute via the injected runner only")
    if host.get("adds_second_gate"):
        findings.append("host adds no second gate; decideRemediation owns gating")
    if host.get("escalation_reads_empty_state"):
        findings.append("escalation tick must read persisted state, not empty state")
    if host.get("live_enablement_in_issue"):
        findings.append("live enablement is a separate operator step")
    return findings


def escalation_phase(persisted_state):
    if not persisted_state:
        return "detected"
    return persisted_state.get("phase", "detected")


def _self_check():
    decide = lambda f, s, c: "restart-collector" if f.get("bad") else None
    ex, st, fi = host_tick(
        [{"name": "feed", "bad": True}, {"name": "pad", "bad": True}],
        {"attempts": []},
        {"restart-collector"},
        decide,
    )
    assert ex == [{"facet": "feed", "action": "restart-collector"}]
    assert st["attempts"] and escalation_phase(st) == "attempted"
    assert any("stateful" in f for f in fi)
    good = {
        "persists_state_durably": True,
        "loads_state_on_tick": True,
        "injected_runner": True,
        "adds_second_gate": False,
        "escalation_reads_empty_state": False,
        "live_enablement_in_issue": False,
    }
    assert validate_host(good) == []
    print("remediation_host_guard self-check ok")


if __name__ == "__main__":
    _self_check()
