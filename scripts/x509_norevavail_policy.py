#!/usr/bin/env python3
"""X.509 short-lived certificate / id-ce-noRevAvail policy (#26948).

RFC 9608 defines id-ce-noRevAvail (2.5.29.56): a leaf certificate asserts
that no revocation information is available, so a relying party must not
fail it for missing CRL/OCSP -- but only as a guardrail for genuinely
short-lived certificates.  This module is the verification-side policy:

- noRevAvail on a CA certificate is always rejected (CA revocation must
  remain checkable).
- noRevAvail alongside CRL distribution points or an OCSP responder is a
  contradiction and is rejected.
- noRevAvail is accepted only when the validity window is within the
  short-lived bound; a long-lived certificate cannot opt out of
  revocation checking.
- The extension must be non-critical (RFC 9608) and its value NULL.
- Without noRevAvail, revocation checking stays required; a short-lived
  certificate without it is accepted but warned about, because checkers
  that hard-fail on unavailable revocation data will break it.
"""
from __future__ import annotations

import json
import sys
from datetime import datetime, timezone

NOREVAVAIL_OID = "2.5.29.56"
DEFAULT_MAX_VALIDITY_DAYS = 10.0


def _parse_time(value):
    if value is None or isinstance(value, datetime):
        return value
    return datetime.fromisoformat(str(value).replace("Z", "+00:00"))


def evaluate(cert: dict, *, max_validity_days: float = DEFAULT_MAX_VALIDITY_DAYS,
             now: datetime | None = None) -> dict:
    """Evaluate a parsed certificate description.

    cert keys: is_ca, not_before, not_after (ISO strings or datetimes),
    extensions: [{oid, critical, value}], has_crl_dp, has_ocsp.
    Returns {decision, revocation_check_required, validity_days, reasons}.
    """
    reasons: list[str] = []
    now = now or datetime.now(timezone.utc)
    not_before = _parse_time(cert.get("not_before"))
    not_after = _parse_time(cert.get("not_after"))
    if not_before is None or not_after is None:
        return {"decision": "reject", "revocation_check_required": True,
                "validity_days": None,
                "reasons": ["missing validity window"]}
    validity_days = (not_after - not_before).total_seconds() / 86400.0
    if validity_days <= 0:
        reasons.append("validity window is empty or inverted")
    if now < not_before:
        reasons.append("certificate not yet valid")
    if now > not_after:
        reasons.append("certificate expired")

    exts = [e for e in cert.get("extensions") or []
            if e.get("oid") == NOREVAVAIL_OID]
    if len(exts) > 1:
        reasons.append("duplicate id-ce-noRevAvail extension")
    has_norev = bool(exts)
    short_lived = 0 < validity_days <= max_validity_days

    if has_norev:
        ext = exts[0]
        if cert.get("is_ca"):
            reasons.append("id-ce-noRevAvail on a CA certificate")
        if ext.get("critical"):
            reasons.append("id-ce-noRevAvail must be non-critical")
        if ext.get("value") not in (None, "NULL"):
            reasons.append("id-ce-noRevAvail value must be NULL")
        if cert.get("has_crl_dp"):
            reasons.append(
                "id-ce-noRevAvail contradicts CRL distribution points")
        if cert.get("has_ocsp"):
            reasons.append(
                "id-ce-noRevAvail contradicts an OCSP responder (AIA)")
        if not short_lived:
            reasons.append(
                f"id-ce-noRevAvail requires validity <= "
                f"{max_validity_days:g} days, got {validity_days:.2f}")

    if reasons:
        return {"decision": "reject", "revocation_check_required": True,
                "validity_days": validity_days, "reasons": reasons}
    if has_norev:
        return {"decision": "accept", "revocation_check_required": False,
                "validity_days": validity_days,
                "reasons": ["short-lived leaf with id-ce-noRevAvail; "
                            "revocation check waived per RFC 9608"]}
    warnings = []
    if short_lived and not cert.get("has_crl_dp") and not cert.get("has_ocsp"):
        warnings.append(
            "short-lived certificate without id-ce-noRevAvail and without "
            "CRL/OCSP pointers: strict checkers may hard-fail it")
    return {"decision": "accept", "revocation_check_required": True,
            "validity_days": validity_days, "reasons": warnings}


def main(argv: list[str]) -> int:
    cert = json.loads(argv[1]) if len(argv) > 1 else {
        "is_ca": False,
        "not_before": "2026-12-24T00:00:00Z",
        "not_after": "2026-12-30T00:00:00Z",
        "extensions": [{"oid": NOREVAVAIL_OID, "critical": False,
                        "value": None}],
        "has_crl_dp": False, "has_ocsp": False,
    }
    result = evaluate(cert, now=datetime(2026, 12, 24, tzinfo=timezone.utc))
    print(json.dumps(result, indent=2))
    return 0 if result["decision"] == "accept" else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
