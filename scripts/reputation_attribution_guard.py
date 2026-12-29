#!/usr/bin/env python3
"""Guard for developing-today/code#10185: evidence-based reputation.

Reputation may move local priority/class only on accountable evidence:
an invalid signature is charged only to the proven accountable supplying
peer (otherwise unattributed), contradiction evidence is an input, not
a verdict, and hysteresis prevents threshold oscillation. Rollback
disables reputation-based changes; it never loosens the signature gate.
"""


def evaluate(plan):
    findings = []
    if not plan.get("invalid_signature_charged_only_to_proven_supplier"):
        findings.append(
            "invalid signature must be charged only to the proven "
            "accountable supplying peer"
        )
    if not plan.get("unproven_attribution_recorded_unattributed"):
        findings.append("unproven attribution must be recorded unattributed")
    if plan.get("contradiction_evidence_treated_as_verdict"):
        findings.append("contradiction evidence is a rating input, not a verdict")
    if not plan.get("hysteresis_prevents_threshold_oscillation"):
        findings.append("hysteresis must prevent threshold oscillation")
    if not plan.get("reputation_effects_local_only"):
        findings.append("reputation effects must stay local priority/class inputs")
    if not plan.get("class_change_requires_evidence_threshold"):
        findings.append(
            "class changes require the evidence threshold, not a single rating"
        )
    if plan.get("rollback_loosens_signature_gate"):
        findings.append("rollback must never loosen the signature gate")
    if not plan.get("rollback_restores_manual_local_policy"):
        findings.append("rollback must restore manual local policy")
    return findings


GOOD_PLAN = {
    "invalid_signature_charged_only_to_proven_supplier": True,
    "unproven_attribution_recorded_unattributed": True,
    "contradiction_evidence_treated_as_verdict": False,
    "hysteresis_prevents_threshold_oscillation": True,
    "reputation_effects_local_only": True,
    "class_change_requires_evidence_threshold": True,
    "rollback_loosens_signature_gate": False,
    "rollback_restores_manual_local_policy": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("reputation_attribution_guard self-check PASS")


if __name__ == "__main__":
    main()
