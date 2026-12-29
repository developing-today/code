#!/usr/bin/env python3
"""Keyless-custody recovery/rebind policy core (#13710).

Bounded slice: recovering an account-pointer binding to a new client-held
ID key. Recovery is the weakest door in a keyless system, so it must never
be easier than the login it replaces: proof of the old key or a quorum of
pre-registered recovery factors, a cooling-off window during which the old
key can veto, immediate revocation of the old binding on completion, and an
audit record naming every factor used. Live wiring stays open.
"""

from __future__ import annotations

import sys

MIN_RECOVERY_FACTORS = 2
MIN_COOLING_OFF_SECONDS = 86_400
ALLOWED_FACTORS = {
    "old-key-proof",
    "recovery-code",
    "hardware-key",
    "trusted-contact",
    "oidc-rebind",
}


def validate_recovery(req: dict, now: int) -> list[str]:
    findings: list[str] = []
    factors = req.get("factors") or []
    if not isinstance(factors, list) or not factors:
        return ["recovery with no factors refused"]
    unknown = [f for f in factors if f not in ALLOWED_FACTORS]
    if unknown:
        findings.append(f"unregistered recovery factor refused: {unknown}")
    if len(set(factors)) != len(factors):
        findings.append("duplicate recovery factor counted twice refused")
    distinct = set(factors) & ALLOWED_FACTORS
    if "old-key-proof" not in distinct and len(distinct) < MIN_RECOVERY_FACTORS:
        findings.append(
            f"recovery without old-key proof needs >= {MIN_RECOVERY_FACTORS} "
            "distinct pre-registered factors"
        )
    if req.get("email_link_only"):
        findings.append(
            "recovery by email link alone refused "
            "(mailbox compromise must not rebind the ID key)"
        )
    if not req.get("new_key_challenge_verified"):
        findings.append("new ID key must prove possession before rebind")
    if req.get("new_key_fingerprint") == req.get("old_key_fingerprint"):
        findings.append("rebind to the same key is not a recovery")
    started = req.get("cooling_off_started_at")
    if "old-key-proof" not in distinct:
        if not isinstance(started, int) or isinstance(started, bool):
            findings.append("cooling-off start must be recorded")
        elif now - started < MIN_COOLING_OFF_SECONDS:
            findings.append(
                f"cooling-off window ({MIN_COOLING_OFF_SECONDS}s) not elapsed: "
                "old key may still veto"
            )
        if req.get("old_key_vetoed"):
            findings.append("old key vetoed this recovery: refused")
    if not req.get("old_binding_revoked_on_complete"):
        findings.append(
            "old binding must be revoked when recovery completes "
            "(two live bindings for one account refused)"
        )
    if not req.get("audit_record_names_factors"):
        findings.append("audit record must name every recovery factor used")
    return findings


def _self_check() -> int:
    req = {
        "factors": ["recovery-code", "hardware-key"],
        "new_key_challenge_verified": True,
        "new_key_fingerprint": "new",
        "old_key_fingerprint": "old",
        "cooling_off_started_at": 0,
        "old_binding_revoked_on_complete": True,
        "audit_record_names_factors": True,
    }
    assert validate_recovery(req, MIN_COOLING_OFF_SECONDS) == []
    assert validate_recovery(
        dict(req, factors=["recovery-code"]), MIN_COOLING_OFF_SECONDS
    )
    assert validate_recovery(req, 60)
    print("keyless_custody_recovery_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
