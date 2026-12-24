#!/usr/bin/env python3
"""Guard for #9077: SSO for fleet services.

External login (GitHub/Google/Microsoft) is allowlisted to Drew for
now; the devtoday OIDC provider carries basic roles; account linking
joins doors to one account only with proof of both sides — never by
email match alone — and a linked door never widens the allowlist.
"""
from __future__ import annotations

PROVIDERS = ("github", "google", "microsoft")
ROLES = ("owner", "orchestrator", "agent", "read-only")


def audit(record: dict) -> list[str]:
    findings: list[str] = []
    ext = record.get("external_login") or {}
    for p in PROVIDERS:
        if p not in (ext.get("providers") or []):
            findings.append(f"external login: {p} not offered")
    if not ext.get("allowlist"):
        findings.append("external login: no allowlist — must be gated to Drew")
    if ext.get("allowlist_open_signup"):
        findings.append("external login: open signup widens past the allowlist")
    idp = record.get("devtoday_idp") or {}
    if not idp.get("oidc_provider"):
        findings.append("devtoday IdP: no OIDC provider stood up")
    for role in idp.get("roles") or []:
        if role not in ROLES:
            findings.append(f"devtoday IdP: unknown role {role!r}")
    if not idp.get("roles"):
        findings.append("devtoday IdP: no basic roles declared")
    if not idp.get("sso_button"):
        findings.append("devtoday IdP: no 'devtoday SSO' button offered to apps")
    link = record.get("account_linking") or {}
    if not link.get("one_account"):
        findings.append("account linking: doors do not resolve to one account")
    if link.get("auto_link_by_email"):
        findings.append("account linking: auto-link by email match is forbidden")
    if not link.get("proof_both_sides"):
        findings.append("account linking: linking requires proof of both doors")
    if link.get("linked_door_widens_allowlist"):
        findings.append("account linking: a linked door must not widen the allowlist")
    return findings


def _self_check() -> None:
    good = {"external_login": {"providers": list(PROVIDERS),
                               "allowlist": ["drew"]},
            "devtoday_idp": {"oidc_provider": True, "roles": list(ROLES),
                             "sso_button": True},
            "account_linking": {"one_account": True, "proof_both_sides": True}}
    assert audit(good) == [], audit(good)
    print("fleet_sso_guard self-check OK")


if __name__ == "__main__":
    _self_check()
