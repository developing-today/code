#!/usr/bin/env python3
"""Own-IdP token lifetime policy core (#13658).

Bounded slice: access/refresh token lifetimes for the fleet OIDC/SAML IdP,
refresh-token rotation with reuse detection (a replayed predecessor revokes
the whole family), and a bounded clock-skew allowance. Long-lived bearer
tokens are the failure mode this refuses. Live wiring stays open.
"""

from __future__ import annotations

import sys

MAX_ACCESS_SECONDS = 3_600
MAX_REFRESH_SECONDS = 30 * 86_400
MAX_CLOCK_SKEW_SECONDS = 300


def _bad_int(v) -> bool:
    return not isinstance(v, int) or isinstance(v, bool)


def validate_token_policy(policy: dict) -> list[str]:
    findings: list[str] = []
    access = policy.get("access_token_seconds")
    if _bad_int(access) or access <= 0 or access > MAX_ACCESS_SECONDS:
        findings.append(
            f"access_token_seconds must be an integer in 1..{MAX_ACCESS_SECONDS}"
        )
    refresh = policy.get("refresh_token_seconds")
    if _bad_int(refresh) or refresh <= 0 or refresh > MAX_REFRESH_SECONDS:
        findings.append(
            f"refresh_token_seconds must be an integer in 1..{MAX_REFRESH_SECONDS}"
        )
    if not _bad_int(access) and not _bad_int(refresh) and refresh < access:
        findings.append("refresh lifetime shorter than access lifetime is incoherent")
    if not policy.get("refresh_rotation"):
        findings.append("refresh tokens must rotate on every use")
    if not policy.get("reuse_revokes_family"):
        findings.append("refresh-token reuse must revoke the whole token family")
    if policy.get("refresh_token_reusable"):
        findings.append("reusable (non-rotating) refresh tokens refused")
    skew = policy.get("clock_skew_seconds")
    if _bad_int(skew) or skew < 0 or skew > MAX_CLOCK_SKEW_SECONDS:
        findings.append(
            f"clock_skew_seconds must be an integer in 0..{MAX_CLOCK_SKEW_SECONDS}"
        )
    if policy.get("implicit_flow_enabled"):
        findings.append("implicit flow refused (tokens in URL fragments leak)")
    if not policy.get("pkce_required"):
        findings.append("PKCE must be required for authorization-code flow")
    return findings


def check_refresh_presentation(
    presented_id: str, current_id: str, family_ids: set[str]
) -> tuple[bool, list[str]]:
    """Return (accepted, findings). Reuse of a predecessor revokes the family."""
    if presented_id == current_id and presented_id in family_ids:
        return True, []
    if presented_id in family_ids:
        return False, ["refresh-token reuse detected: revoke entire family"]
    return False, ["unknown refresh token refused"]


def _self_check() -> int:
    policy = {
        "access_token_seconds": 900,
        "refresh_token_seconds": 7 * 86_400,
        "refresh_rotation": True,
        "reuse_revokes_family": True,
        "clock_skew_seconds": 60,
        "pkce_required": True,
    }
    assert validate_token_policy(policy) == []
    assert validate_token_policy(dict(policy, access_token_seconds=86_400))
    ok, _ = check_refresh_presentation("b", "b", {"a", "b"})
    assert ok
    ok, findings = check_refresh_presentation("a", "b", {"a", "b"})
    assert not ok and findings
    print("idp_token_lifetime_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
