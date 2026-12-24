#!/usr/bin/env python3
"""RFC 7250 Raw Public Key SPKI pin verifier checklist (#25660).

RawPublicKey mode removes X.509 path validation, so the peer key
itself must be authenticated out of band: an explicit SHA-256
DER-SPKI allowlist or a DANE verifier. Anything else fails closed
with the unsupported_certificate alert (48) on mismatch -- never
a silent fallback to unauthenticated encryption.
"""

import base64
import hashlib
import hmac
import re

ALERT_UNSUPPORTED_CERTIFICATE = 48
_HEX64 = re.compile(r"^[0-9a-fA-F]{64}$")


def spki_pin(spki_der):
    """SHA-256 of the DER SubjectPublicKeyInfo, hex encoded."""
    return hashlib.sha256(bytes(spki_der)).hexdigest()


def normalize_pin(pin):
    """Accept hex or base64 SHA-256 pins; return lowercase hex or None."""
    pin = str(pin or "").strip()
    if _HEX64.match(pin):
        return pin.lower()
    try:
        raw = base64.b64decode(pin, validate=True)
    except Exception:
        return None
    if len(raw) != 32:
        return None
    return raw.hex()


def verify_peer(spki_der, pins, dane_verifier=None):
    """Decide one peer. Returns dict; rejection always fails closed."""
    presented = spki_pin(spki_der)
    normalized = [p for p in (normalize_pin(p) for p in pins or []) if p]
    for pin in normalized:
        if hmac.compare_digest(pin, presented):
            return {"accepted": True, "via": "spki-allowlist", "alert": None}
    if dane_verifier is not None and dane_verifier(presented):
        return {"accepted": True, "via": "dane", "alert": None}
    return {
        "accepted": False,
        "via": None,
        "alert": ALERT_UNSUPPORTED_CERTIFICATE,
        "reason": "raw public key not in allowlist and no DANE verifier accepted it",
    }


def validate_config(cfg):
    findings = []

    def add(rule, message):
        findings.append({"rule": rule, "message": message})

    if not cfg.get("raw_public_key"):
        return findings
    pins = cfg.get("spki_pins") or []
    bad = [p for p in pins if normalize_pin(p) is None]
    if bad:
        add(
            "pin-malformed", "SPKI pins must be SHA-256 hex/base64 digests: %r" % (bad,)
        )
    if not pins and not cfg.get("dane_verifier"):
        add(
            "pin-allowlist-required",
            "RawPublicKey mode requires an out-of-band SHA-256 "
            "DER-SPKI allowlist or a DANE verifier",
        )
    if (
        pins
        and len({normalize_pin(p) for p in pins}) < 2
        and not cfg.get("dane_verifier")
    ):
        add(
            "pin-rotation",
            "single SPKI pin: publish a backup pin before rotating "
            "the peer key or every client fails closed",
        )
    if cfg.get("fallback_to_x509") and not cfg.get("fallback_explicit"):
        add(
            "fallback-not-explicit",
            "silent fallback from RawPublicKey to X.509 changes the "
            "authentication model; make it an explicit opt-in",
        )
    if cfg.get("accept_unpinned"):
        add(
            "accept-unpinned",
            "accepting unpinned raw keys is unauthenticated "
            "encryption; mismatch must fail closed with "
            "unsupported_certificate",
        )
    cert_types = cfg.get("cert_types") or []
    if cert_types and "RawPublicKey" not in cert_types:
        add(
            "cert-type-not-negotiated",
            "raw_public_key enabled but RawPublicKey absent from "
            "negotiated cert_types %r" % (cert_types,),
        )
    return findings


def main():
    der = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00" + b"\x01" * 32
    pin = spki_pin(der)
    assert verify_peer(der, [pin])["accepted"]
    rejected = verify_peer(der, ["00" * 32])
    assert not rejected["accepted"]
    assert rejected["alert"] == ALERT_UNSUPPORTED_CERTIFICATE
    assert (
        validate_config({"raw_public_key": True, "spki_pins": [pin, "11" * 32]}) == []
    )
    print("rfc7250_raw_public_key_pin: ok")


if __name__ == "__main__":
    main()
