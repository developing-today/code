#!/usr/bin/env python3
"""X.509 linter rules for RFC 9295 Curve25519/Curve448 keys (#27128).

Algorithm OIDs (RFC 8410): X25519 1.3.101.110, X448 1.3.101.111,
Ed25519 1.3.101.112, Ed448 1.3.101.113.

Negative keyUsage constraints:
- X25519/X448 are key-agreement only: keyEncipherment, dataEncipherment
  and digitalSignature must never be asserted; keyAgreement is required.
- Ed25519/Ed448 are signature only: keyEncipherment, dataEncipherment
  and keyAgreement must never be asserted; digitalSignature is required
  on end-entity certs, and keyCertSign/cRLSign are CA-only bits that an
  end-entity Ed cert must not carry.
"""
import sys

ALGORITHMS = {
    "1.3.101.110": "X25519",
    "1.3.101.111": "X448",
    "1.3.101.112": "Ed25519",
    "1.3.101.113": "Ed448",
    "X25519": "X25519",
    "X448": "X448",
    "Ed25519": "Ed25519",
    "Ed448": "Ed448",
}
AGREEMENT = {"X25519", "X448"}
SIGNING = {"Ed25519", "Ed448"}


def lint(cert):
    """cert: {algorithm, key_usage: [...]|None, is_ca: bool}."""
    findings = []
    alg = ALGORITHMS.get(cert.get("algorithm"))
    if alg is None:
        return findings  # not a Curve25519/448 cert; other linters own it
    ku = cert.get("key_usage")
    if ku is None:
        return [f"{alg}: keyUsage extension missing"]
    ku = set(ku)
    is_ca = bool(cert.get("is_ca"))

    if alg in AGREEMENT:
        for bit in ("keyEncipherment", "dataEncipherment", "digitalSignature"):
            if bit in ku:
                findings.append(f"{alg}: {bit} forbidden (key-agreement only)")
        if "keyAgreement" not in ku:
            findings.append(f"{alg}: keyAgreement required")
        if not is_ca and ("keyCertSign" in ku or "cRLSign" in ku):
            findings.append(f"{alg}: end-entity cert asserts CA keyUsage bits")

    if alg in SIGNING:
        for bit in ("keyEncipherment", "dataEncipherment", "keyAgreement"):
            if bit in ku:
                findings.append(f"{alg}: {bit} forbidden (signature only)")
        if not is_ca:
            if "digitalSignature" not in ku:
                findings.append(f"{alg}: end-entity cert requires digitalSignature")
            for bit in ("keyCertSign", "cRLSign"):
                if bit in ku:
                    findings.append(f"{alg}: end-entity cert asserts {bit}")
        else:
            if "keyCertSign" not in ku:
                findings.append(f"{alg}: CA cert requires keyCertSign")
    return findings


def self_check():
    assert lint({"algorithm": "1.3.101.110", "key_usage": ["keyAgreement"]}) == []
    assert lint({"algorithm": "Ed25519", "key_usage": ["digitalSignature"]}) == []
    assert lint({"algorithm": "X25519",
                 "key_usage": ["keyAgreement", "keyEncipherment"]})
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("x509_rfc9295_lint self-check ok")
