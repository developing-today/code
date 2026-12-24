#!/usr/bin/env python3
"""Guard for #13658: our own OIDC/SAML/SSO identity provider.

Bounded slice: relying-party onboarding validation. A new service joins by
registering a relying party with our provider (config only), signing keys
come from our own PKI and rotate with overlap, and no service class may
fall back to a vendor IdP or a one-off sign-in scheme.
"""
from __future__ import annotations

PROTOCOLS = {"oidc", "saml"}
SERVICE_CLASSES = {"pm-stack", "mcpx-door", "desktop-commander-door",
                   "openchamber", "fleet-surface"}
ALLOWED_SCOPES = {"openid", "profile", "email", "groups", "offline_access"}


def validate_rp(rp: dict) -> list[str]:
    findings = []
    if rp.get("protocol") not in PROTOCOLS:
        findings.append("protocol-not-oidc-or-saml")
    if rp.get("service_class") not in SERVICE_CLASSES:
        findings.append("unknown-service-class")
    if rp.get("vendor_idp"):
        findings.append("vendor-idp-fallback")
    if rp.get("one_off_signin"):
        findings.append("one-off-signin-scheme")
    if not rp.get("config_only_onboarding"):
        findings.append("onboarding-not-config-only")
    for uri in rp.get("redirect_uris", []):
        if not uri.startswith("https://"):
            findings.append("redirect-uri-not-https")
        if "*" in uri:
            findings.append("redirect-uri-wildcard")
        if "#" in uri:
            findings.append("redirect-uri-fragment")
    if rp.get("protocol") == "oidc" and not rp.get("redirect_uris"):
        findings.append("oidc-rp-without-redirect-uri")
    if rp.get("protocol") == "saml" and not rp.get("acs_url", "").startswith("https://"):
        findings.append("saml-acs-not-https")
    for scope in rp.get("scopes", []):
        if scope not in ALLOWED_SCOPES:
            findings.append(f"scope-not-allowlisted:{scope}")
    return findings


def validate_signing_keys(keys: list[dict]) -> list[str]:
    findings = []
    active = [k for k in keys if k.get("state") == "active"]
    if not active:
        findings.append("no-active-signing-key")
    for k in keys:
        if k.get("issuer") != "own-pki":
            findings.append("signing-key-not-own-pki")
    rotating = [k for k in keys if k.get("state") == "rotating-in"]
    if rotating and not active:
        findings.append("rotation-without-overlap")
    if len(active) > 2:
        findings.append("too-many-active-keys")
    return findings


def story_coverage(rps: list[dict]) -> list[str]:
    """Done-at-story-level needs one RP per service class."""
    covered = {rp.get("service_class") for rp in rps
               if not validate_rp(rp)}
    return [f"service-class-uncovered:{c}"
            for c in sorted(SERVICE_CLASSES - covered)]


def _self_check() -> None:
    good = {"protocol": "oidc", "service_class": "pm-stack",
            "config_only_onboarding": True,
            "redirect_uris": ["https://pm.example/cb"],
            "scopes": ["openid", "groups"]}
    assert validate_rp(good) == []
    assert "vendor-idp-fallback" in validate_rp({**good, "vendor_idp": True})
    assert validate_signing_keys(
        [{"state": "active", "issuer": "own-pki"}]) == []
    print("idp_sso_onboarding_guard self-check ok")


if __name__ == "__main__":
    _self_check()
