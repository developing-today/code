#!/usr/bin/env python3
"""#13710: keyless-custody login — binding/flow guard core.

Bounded slice: the invariants of the chosen design. OIDC is an
account-pointer binding and OPAQUE (RFC 9807) is the password login,
both over one client-generated, client-held ID signing key. The
authorizer never possesses or can use the ID key; an authenticated
OIDC session or a password reset is never sufficient to update a
binding; login success alone never authorises an ID operation.
"""

from __future__ import annotations

BINDING_DOMAIN = "id/login-binding/v1"
UPDATE_AUTHORITIES = ("id-key-signature", "recovery-threshold")


def check_binding(binding: dict) -> list[str]:
    findings: list[str] = []
    if binding.get("domain") != BINDING_DOMAIN:
        findings.append("bad-binding-domain")
    for field in (
        "id_public_key",
        "custody_profile",
        "recovery_commitment_hash",
        "signature",
    ):
        if not binding.get(field):
            findings.append(f"binding-missing-{field}")
    pointer = binding.get("account_pointer") or {}
    if not (pointer.get("issuer") and pointer.get("subject_hash")) and not pointer.get(
        "opaque_account_id"
    ):
        findings.append("binding-missing-account-pointer")
    if binding.get("authorizer_holds_id_key"):
        findings.append("authorizer-holds-id-key")
    return findings


def check_binding_update(update: dict) -> list[str]:
    findings: list[str] = []
    if update.get("authority") not in UPDATE_AUTHORITIES:
        findings.append("binding-update-authority-insufficient")
    if update.get("via_oidc_session") or update.get("via_password_reset"):
        findings.append("binding-update-via-session-or-reset")
    return findings


def check_oidc_flow(flow: dict) -> list[str]:
    findings: list[str] = []
    if flow.get("grant") != "authorization-code":
        findings.append("oidc-grant-not-authorization-code")
    if not flow.get("pkce"):
        findings.append("oidc-pkce-missing")
    claims = flow.get("id_token_claims_checked") or []
    for claim in ("iss", "aud", "exp", "nonce"):
        if claim not in claims:
            findings.append(f"oidc-claim-unchecked-{claim}")
    if not flow.get("signature_checked"):
        findings.append("oidc-signature-unchecked")
    if flow.get("pointer_beyond_iss_sub"):
        findings.append("oidc-pointer-beyond-iss-sub")
    if flow.get("login_authorises_id_operation"):
        findings.append("login-alone-authorises-id-operation")
    return findings


def check_opaque_flow(flow: dict) -> list[str]:
    findings: list[str] = []
    if flow.get("server_stores_plaintext_key"):
        findings.append("opaque-server-stores-plaintext-key")
    if not flow.get("client_side_wrap_from_export_key"):
        findings.append("opaque-wrap-not-client-side-export-key")
    stored = set(flow.get("server_stores") or [])
    if not stored <= {"registration-record", "ciphertext"}:
        findings.append("opaque-server-stores-beyond-record-ciphertext")
    if flow.get("oprf_seed_in_argv_or_logs"):
        findings.append("opaque-oprf-seed-exposed")
    return findings


def main() -> int:
    assert (
        check_binding(
            {
                "domain": BINDING_DOMAIN,
                "id_public_key": "pk",
                "custody_profile": "user-held-blob",
                "recovery_commitment_hash": "h",
                "signature": "sig",
                "account_pointer": {"issuer": "iss", "subject_hash": "sh"},
                "authorizer_holds_id_key": False,
            }
        )
        == []
    )
    assert check_binding_update({"authority": "id-key-signature"}) == []
    print("keyless_custody_login_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
