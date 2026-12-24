#!/usr/bin/env python3
"""Lint core for #25681: TLS/DTLS 1.2 CBC encrypt_then_mac(22) audit.

Any remaining CBC endpoint must require encrypt-then-MAC (RFC 7366),
retain that state across rehandshakes, and carry a retirement plan;
AEAD / TLS 1.3 endpoints need none of it. Legacy suites and
compression alongside CBC are findings in their own right.
"""

from __future__ import annotations

_LEGACY = ("RC4", "3DES", "DES_", "NULL", "EXPORT", "MD5", "anon")


def _is_cbc(suite):
    return "_CBC_" in suite.upper() or suite.upper().endswith("_CBC_SHA")


def evaluate(endpoints):
    findings = []
    for ep in endpoints:
        name = ep.get("name")
        suites = ep.get("cipherSuites") or []
        versions = ep.get("versions") or []
        legacy = [s for s in suites if any(tok in s.upper() for tok in _LEGACY)]
        if legacy:
            findings.append(
                {"code": "legacy-cipher-suite", "endpoint": name, "suites": legacy}
            )
        if ep.get("compression"):
            findings.append({"code": "tls-compression-enabled", "endpoint": name})
        cbc = [s for s in suites if _is_cbc(s)]
        if not cbc:
            continue
        if not any(v in versions for v in ("TLS1.2", "DTLS1.2")):
            findings.append(
                {"code": "cbc-outside-tls12", "endpoint": name, "suites": cbc}
            )
        if not ep.get("encryptThenMacRequired"):
            findings.append(
                {
                    "code": "cbc-without-encrypt-then-mac",
                    "endpoint": name,
                    "suites": cbc,
                }
            )
        if ep.get("encryptThenMacFallback"):
            findings.append(
                {"code": "encrypt-then-mac-fallback-allowed", "endpoint": name}
            )
        if ep.get("rehandshakeResetsEtm"):
            findings.append({"code": "rehandshake-drops-etm-state", "endpoint": name})
        if ep.get("renegotiation") and not ep.get("secureRenegotiation"):
            findings.append(
                {"code": "insecure-renegotiation-with-cbc", "endpoint": name}
            )
        if not ep.get("cbcRetirementPlan"):
            findings.append({"code": "cbc-retirement-plan-missing", "endpoint": name})
    return findings


def _self_check():
    ok = [
        {
            "name": "api",
            "versions": ["TLS1.3"],
            "cipherSuites": ["TLS_AES_256_GCM_SHA384"],
        }
    ]
    assert evaluate(ok) == []
    cbc_ok = [
        {
            "name": "legacy",
            "versions": ["TLS1.2"],
            "cipherSuites": ["TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256"],
            "encryptThenMacRequired": True,
            "cbcRetirementPlan": "retire 2027-Q1",
        }
    ]
    assert evaluate(cbc_ok) == []
    bad = [
        {
            "name": "old",
            "versions": ["DTLS1.2"],
            "cipherSuites": ["TLS_RSA_WITH_AES_256_CBC_SHA"],
        }
    ]
    codes = {f["code"] for f in evaluate(bad)}
    assert codes == {"cbc-without-encrypt-then-mac", "cbc-retirement-plan-missing"}, (
        codes
    )
    print("tls_cbc_etm_lint self-check ok")


if __name__ == "__main__":
    _self_check()
