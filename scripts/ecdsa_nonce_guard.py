#!/usr/bin/env python3
"""ECDSA nonce guard (#25802, RFC 6979).

ECDSA leaks the private key if a nonce repeats or is biased, so no
signing path may rely solely on raw OS RNG for k: nonces come from
RFC 6979 HMAC-DRBG derivation (with rejection sampling into
[1, n-1]), and hardware-exposed signers add hedged extra entropy so
a fault/RNG failure does not silently repeat a nonce.
"""

import re
import sys

ACCEPTED_MODES = {"rfc6979", "hedged", "rfc6979+hedged"}
RAW_RNG_SIGN_RE = re.compile(
    r"""(?:OsRng|os\.urandom|getrandom|rand::random|thread_rng)"""
    r"""[^\n]{0,80}(?:sign|nonce|\bk\b)"""
    r"""|(?:sign|nonce)[^\n]{0,80}"""
    r"""(?:OsRng|os\.urandom|getrandom|rand::random|thread_rng)"""
)
RANDOM_NONCE_RE = re.compile(r"""\b(?:nonce|k)\s*=\s*(?:rand|random|OsRng|getrandom)""")


def check_signer_config(cfg):
    """Findings for one signer configuration dict."""
    findings = []
    if not isinstance(cfg, dict) or not cfg:
        return ["ecdsa: empty signer config, nonce mode unverified"]
    mode = str(cfg.get("nonce_mode", "")).lower()
    if mode not in ACCEPTED_MODES:
        findings.append(
            f"ecdsa: nonce_mode {mode or '<missing>'!r} is not "
            "RFC 6979 deterministic or hedged derivation; raw OS "
            "RNG alone risks repeat/biased k and key recovery"
        )
    if cfg.get("rejection_sampling") is not True:
        findings.append(
            "ecdsa: no rejection sampling into [1, n-1]; modulo "
            "reduction biases k toward small values"
        )
    if cfg.get("hardware_exposed"):
        if "hedged" not in mode:
            findings.append(
                "ecdsa: hardware-exposed signer without hedged "
                "nonces; a fault can force nonce repetition"
            )
        if not cfg.get("extra_entropy"):
            findings.append(
                "ecdsa: hardware-exposed signer without declared "
                "extra entropy mixed into the hedged derivation"
            )
    if cfg.get("nonce_reuse_allowed"):
        findings.append(
            "ecdsa: nonce reuse explicitly allowed; two signatures "
            "sharing k reveal the private key algebraically"
        )
    return findings


def check_signature_batch(signatures):
    """signatures: [(r, message_hash)]. Same r, different hash = reuse."""
    findings = []
    seen = {}
    for r, msg_hash in signatures:
        if r in seen and seen[r] != msg_hash:
            findings.append(
                f"ecdsa: nonce reuse -- r={r!r} signed two "
                "different message hashes; private key is "
                "recoverable from the pair"
            )
        seen.setdefault(r, msg_hash)
    return findings


def audit_source(text):
    """Findings for one signing-path source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty signer, nonce generation unverified"]
    if RANDOM_NONCE_RE.search(text):
        findings.append(
            "source: nonce assigned directly from a random source; "
            "derive k via RFC 6979 HMAC-DRBG with rejection sampling"
        )
    elif (
        RAW_RNG_SIGN_RE.search(text)
        and "6979" not in text
        and "hedged" not in text.lower()
    ):
        findings.append(
            "source: raw OS RNG feeds the signing path with no "
            "RFC 6979 / hedged derivation in sight"
        )
    return findings


def _self_check():
    assert (
        check_signer_config({"nonce_mode": "rfc6979", "rejection_sampling": True}) == []
    )
    assert check_signer_config({"nonce_mode": "os_rng", "rejection_sampling": True})
    assert check_signature_batch([(7, "a"), (7, "a")]) == []
    assert check_signature_batch([(7, "a"), (7, "b")])
    print("ecdsa_nonce_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
