#!/usr/bin/env python3
"""RFC 9334 RATS attestation topology / appraisal checks (#25947).

RATS separates the Attester (produces Evidence), the Verifier
(appraises Evidence against Reference Values and Endorsements and
produces Attestation Results), and the Relying Party (acts on
Results).  The two topologies differ in who carries what:

- Passport: Attester -> Verifier -> (Attestation Result) -> Relying
  Party.  The Relying Party never sees raw Evidence.
- Background-Check: Attester -> Relying Party -> Verifier, and the
  Result returns to the Relying Party, which forwarded Evidence it
  must not appraise itself.

Either way, appraisal is only as fresh as its inputs: stale
Evidence (old nonce / age beyond policy), missing Reference
Values, no Endorser for the attestation key, or a stale trust
anchor store each independently invalidate an accept decision.
"""

from __future__ import annotations

import sys

TOPOLOGIES = ("passport", "background-check")
REQUIRED_ROLES = (
    "attester",
    "verifier",
    "relying_party",
    "endorser",
    "reference_value_provider",
)


def validate_topology(
    topology: str, *, roles, evidence_seen_by, result_seen_by
) -> list[str]:
    """Structural findings for one topology instance.

    ``roles`` names the deployed role components;
    ``evidence_seen_by`` / ``result_seen_by`` name which roles
    handle raw Evidence and Attestation Results respectively.
    """
    findings: list[str] = []
    if topology not in TOPOLOGIES:
        return [f"unknown topology {topology!r}; must be one of {TOPOLOGIES}"]
    roles = set(roles or [])
    for role in REQUIRED_ROLES:
        if role not in roles:
            findings.append(f"missing RATS role: {role}")
    evidence_seen_by = set(evidence_seen_by or [])
    result_seen_by = set(result_seen_by or [])
    if "verifier" not in evidence_seen_by:
        findings.append("verifier never sees evidence; nothing appraises it")
    if topology == "passport" and "relying_party" in evidence_seen_by:
        findings.append(
            "passport model: relying party must receive attestation "
            "results, not raw evidence"
        )
    if topology == "background-check" and "relying_party" not in evidence_seen_by:
        findings.append(
            "background-check model: relying party forwards evidence "
            "to the verifier, so it must handle (not appraise) it"
        )
    if "relying_party" not in result_seen_by:
        findings.append(
            "relying party never sees attestation results; it has nothing to act on"
        )
    return findings


def appraise(
    *,
    evidence_age_seconds: float,
    max_evidence_age_seconds: float,
    nonce_matches: bool,
    reference_values_present: bool,
    endorsement_present: bool,
    trust_anchor_age_seconds: float,
    max_trust_anchor_age_seconds: float,
    claims,
    required_claims,
) -> tuple[bool, list[str]]:
    """Appraisal-policy decision.  Every input is a hard gate:
    a single stale or missing input rejects, and all failures are
    reported together so policy debugging is one pass, not N.
    """
    failures: list[str] = []
    if not nonce_matches:
        failures.append(
            "evidence nonce does not match the challenge (replay or stale evidence)"
        )
    if evidence_age_seconds < 0 or evidence_age_seconds > max_evidence_age_seconds:
        failures.append(
            f"evidence age {evidence_age_seconds:g}s outside "
            f"[0, {max_evidence_age_seconds:g}s] freshness window"
        )
    if not reference_values_present:
        failures.append(
            "no reference values for this attester; evidence cannot be appraised"
        )
    if not endorsement_present:
        failures.append(
            "no endorsement for the attestation key; key provenance is unestablished"
        )
    if (
        trust_anchor_age_seconds < 0
        or trust_anchor_age_seconds > max_trust_anchor_age_seconds
    ):
        failures.append(
            f"trust anchor store age {trust_anchor_age_seconds:g}s exceeds "
            f"{max_trust_anchor_age_seconds:g}s; anchors may be revoked"
        )
    missing = set(required_claims or []) - set(claims or [])
    if missing:
        failures.append(f"evidence missing required claims: {sorted(missing)}")
    return (not failures), failures


def main() -> int:
    findings = validate_topology(
        "passport",
        roles=REQUIRED_ROLES,
        evidence_seen_by={"attester", "verifier"},
        result_seen_by={"verifier", "relying_party"},
    )
    accepted, failures = appraise(
        evidence_age_seconds=5,
        max_evidence_age_seconds=60,
        nonce_matches=True,
        reference_values_present=True,
        endorsement_present=True,
        trust_anchor_age_seconds=3600,
        max_trust_anchor_age_seconds=86400,
        claims={"boot_state", "firmware_version"},
        required_claims={"boot_state"},
    )
    print(
        f"rats_attestation_topology: findings={findings} "
        f"accepted={accepted} failures={failures}"
    )
    return 0 if not findings and accepted else 1


if __name__ == "__main__":
    sys.exit(main())
