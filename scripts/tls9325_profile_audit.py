#!/usr/bin/env python3
"""TLS/DTLS profile audit against RFC 9325 / BCP 195 (issue #25925).

Rejects TLS 1.0/1.1 and DTLS 1.0, NULL/RC4/export/<112-bit and static
RSA cipher suites; requires TLS/DTLS 1.3 to be offered (preferred);
bounds TLS 1.2 session-ticket key rotation and ticket lifetime.
Findings are stable codes; an empty list means the profile conforms.
"""

from __future__ import annotations

FORBIDDEN_VERSIONS = {"tls1.0", "tls1.1", "ssl3", "ssl2", "dtls1.0"}
PREFERRED_VERSIONS = {"tls1.3", "dtls1.3"}
# Substrings (upper-cased) marking forbidden cipher-suite families.
FORBIDDEN_CIPHER_MARKERS = (
    "NULL",
    "RC4",
    "EXPORT",
    "DES_",
    "_DES",
    "3DES",
    "MD5",
    "ANON",
    "ADH",
    "AECDH",
)
# Static RSA key transport: TLS_RSA_WITH_* (no forward secrecy).
STATIC_RSA_PREFIX = "TLS_RSA_WITH_"
MIN_SECURITY_BITS = 112
# RFC 9325: ticket encryption keys must rotate regularly; bound key
# age and the lifetime of tickets issued under one key.
MAX_TICKET_KEY_AGE_HOURS = 24 * 7
MAX_TICKET_LIFETIME_HOURS = 24


def _cipher_bits(name):
    # Key size follows the bulk-cipher name (AES_128_GCM_SHA256 -> 128);
    # the trailing hash size must not be mistaken for it.
    import re

    m = re.search(r"(?:AES|CAMELLIA|SEED|ARIA|CHACHA20)_(\d+)", name)
    if m:
        return int(m.group(1))
    m = re.search(r"(?:DES|RC2|IDEA)(\d+)", name)
    return int(m.group(1)) if m else None


def audit_profile(profile):
    """Return finding codes for one TLS/DTLS profile dict.

    Keys: versions (list), ciphers (list), ticket_key_age_hours,
    ticket_lifetime_hours, prefer_server_ciphers (bool, optional).
    """
    findings = []
    versions = {
        v.lower().replace(" ", "").replace("_", "") for v in profile.get("versions", [])
    }
    versions = {v.replace("tlsv", "tls").replace("dtlsv", "dtls") for v in versions}
    if not versions:
        findings.append("no-versions")
    if versions & FORBIDDEN_VERSIONS:
        findings.append("forbidden-version")
    if versions and not (versions & PREFERRED_VERSIONS):
        findings.append("no-tls13")
    ciphers = profile.get("ciphers", [])
    if not ciphers and versions - PREFERRED_VERSIONS:
        findings.append("no-ciphers-for-legacy-versions")
    for cipher in ciphers:
        upper = cipher.upper()
        if any(marker in upper for marker in FORBIDDEN_CIPHER_MARKERS):
            findings.append(f"forbidden-cipher:{cipher}")
        elif upper.startswith(STATIC_RSA_PREFIX):
            findings.append(f"static-rsa-cipher:{cipher}")
        else:
            bits = _cipher_bits(upper)
            if bits is not None and bits < MIN_SECURITY_BITS:
                findings.append(f"weak-cipher:{cipher}")
    age = profile.get("ticket_key_age_hours")
    if age is not None and age > MAX_TICKET_KEY_AGE_HOURS:
        findings.append("ticket-key-too-old")
    lifetime = profile.get("ticket_lifetime_hours")
    if lifetime is not None and lifetime > MAX_TICKET_LIFETIME_HOURS:
        findings.append("ticket-lifetime-too-long")
    if profile.get("prefer_server_ciphers") is False:
        findings.append("client-cipher-preference")
    return findings


def _good():
    return {
        "versions": ["TLS1.3", "TLS1.2"],
        "ciphers": [
            "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256",
            "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384",
        ],
        "ticket_key_age_hours": 12,
        "ticket_lifetime_hours": 12,
        "prefer_server_ciphers": True,
    }


def _self_check():
    assert audit_profile(_good()) == []
    bad = dict(
        _good(),
        versions=["TLS1.0", "TLS1.2"],
        ciphers=["TLS_RSA_WITH_RC4_128_SHA"],
        ticket_key_age_hours=24 * 30,
    )
    codes = audit_profile(bad)
    assert "forbidden-version" in codes
    assert "no-tls13" in codes
    assert "ticket-key-too-old" in codes
    print("tls9325_profile_audit self-check ok")


if __name__ == "__main__":
    _self_check()
