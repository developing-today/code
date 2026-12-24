#!/usr/bin/env python3
"""X.509 short-lived certificate policy for id-ce-noRevAvail (RFC 9608).

Issue #26948: recognize id-ce-noRevAvail (2.5.29.56) alongside a
maximum-validity-window guardrail for short-lived certificates, while
rejecting noRevAvail on CA certificates or certificates that also carry
CRL/OCSP pointers (contradictory revocation signalling).

Decision values:
  accept_without_revocation_check -- valid noRevAvail short-lived leaf
  require_revocation_check        -- ordinary cert, check CRL/OCSP
  reject                          -- policy violation, do not accept
"""

from __future__ import annotations

NO_REV_AVAIL_OID = "2.5.29.56"
# Local guardrail: noRevAvail is only honoured inside a short validity
# window (ACME short-lived profiles are ~6 days; 10 leaves headroom).
MAX_NO_REV_AVAIL_VALIDITY_DAYS = 10


def evaluate_certificate(cert: dict) -> dict:
    """Evaluate one certificate description against the policy.

    cert keys: is_ca (bool), validity_days (number),
    extensions (list of {"oid": str, "critical": bool}),
    has_crl_distribution_points (bool), has_ocsp_aia (bool).
    """
    reasons: list[str] = []
    extensions = cert.get("extensions") or []
    norev = [e for e in extensions if e.get("oid") == NO_REV_AVAIL_OID]
    validity = cert.get("validity_days")

    if not isinstance(validity, (int, float)) or isinstance(validity, bool):
        return {"decision": "reject", "reasons": ["validity_days missing"]}
    if validity <= 0:
        return {"decision": "reject", "reasons": ["non-positive validity"]}

    if not norev:
        return {
            "decision": "require_revocation_check",
            "reasons": ["no id-ce-noRevAvail extension"],
        }

    if len(norev) > 1:
        reasons.append("duplicate id-ce-noRevAvail extension")
    if cert.get("is_ca"):
        reasons.append("id-ce-noRevAvail on a CA certificate")
    if cert.get("has_crl_distribution_points"):
        reasons.append("id-ce-noRevAvail with CRL distribution points")
    if cert.get("has_ocsp_aia"):
        reasons.append("id-ce-noRevAvail with OCSP AIA pointer")
    if any(e.get("critical") for e in norev):
        # Fail closed: a critical noRevAvail from an issuer we do not
        # recognise must not silently disable revocation checking.
        reasons.append("id-ce-noRevAvail marked critical")
    if validity > MAX_NO_REV_AVAIL_VALIDITY_DAYS:
        reasons.append(
            f"validity {validity}d exceeds short-lived window "
            f"{MAX_NO_REV_AVAIL_VALIDITY_DAYS}d"
        )

    if reasons:
        return {"decision": "reject", "reasons": reasons}
    return {
        "decision": "accept_without_revocation_check",
        "reasons": ["short-lived leaf with id-ce-noRevAvail, no CRL/OCSP pointers"],
    }


def audit_certificates(certs: list[dict]) -> dict:
    decisions = [evaluate_certificate(c) for c in certs]
    counts: dict[str, int] = {}
    for d in decisions:
        counts[d["decision"]] = counts.get(d["decision"], 0) + 1
    return {"counts": counts, "decisions": decisions}


if __name__ == "__main__":
    sample = {
        "is_ca": False,
        "validity_days": 6,
        "extensions": [{"oid": NO_REV_AVAIL_OID, "critical": False}],
        "has_crl_distribution_points": False,
        "has_ocsp_aia": False,
    }
    print("x509_norevavail_policy:", evaluate_certificate(sample)["decision"])
