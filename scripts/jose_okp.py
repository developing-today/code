#!/usr/bin/env python3
"""Strict JOSE OKP curve-to-algorithm verifier (#25811).

RFC 8037 registers OKP curves for two disjoint uses: Ed25519/Ed448
sign (EdDSA) and X25519/X448 agree keys (ECDH-ES). A key from one
family must never be accepted for the other family's operation, even
though both are ``kty: OKP``. RFC 7638 thumbprints hash only the
required members ``{crv, kty, x}`` in lexicographic order.
"""

from __future__ import annotations

import base64
import hashlib
import json
import re

SIGNING_CURVES = {"Ed25519": 32, "Ed448": 57}
AGREEMENT_CURVES = {"X25519": 32, "X448": 56}
PURPOSES = {"eddsa": SIGNING_CURVES, "ecdh-es": AGREEMENT_CURVES}
_B64URL = re.compile(r"^[A-Za-z0-9_-]+$")


class OkpError(ValueError):
    pass


def _decode_x(value: object, crv: str, length: int) -> bytes:
    if not isinstance(value, str) or not _B64URL.match(value):
        raise OkpError("x must be unpadded base64url")
    try:
        raw = base64.urlsafe_b64decode(value + "=" * (-len(value) % 4))
    except Exception as exc:  # binascii.Error and friends
        raise OkpError("x is not valid base64url") from exc
    if len(raw) != length:
        raise OkpError(f"x for {crv} must decode to {length} bytes, got {len(raw)}")
    # Canonical encoding only: re-encoding must round-trip, so padded
    # or trailing-bit variants of the same key are refused.
    if base64.urlsafe_b64encode(raw).rstrip(b"=").decode() != value:
        raise OkpError("x is not the canonical base64url encoding")
    return raw


def validate_okp_jwk(jwk: object, purpose: str) -> dict:
    """Return the validated public JWK or raise OkpError.

    ``purpose`` is ``eddsa`` or ``ecdh-es``; a curve from the other
    family is rejected, as are private keys (``d`` present) on a
    verifier surface.
    """
    if purpose not in PURPOSES:
        raise OkpError(f"unknown purpose {purpose!r}")
    if not isinstance(jwk, dict):
        raise OkpError("JWK must be an object")
    if jwk.get("kty") != "OKP":
        raise OkpError("kty must be OKP")
    if "d" in jwk:
        raise OkpError("private key material must not reach a verifier")
    crv = jwk.get("crv")
    allowed = PURPOSES[purpose]
    if crv not in SIGNING_CURVES and crv not in AGREEMENT_CURVES:
        raise OkpError(f"unknown OKP curve {crv!r}")
    if crv not in allowed:
        raise OkpError(f"curve {crv} is not valid for {purpose}")
    _decode_x(jwk.get("x"), crv, allowed[crv])
    alg = jwk.get("alg")
    expected = "EdDSA" if purpose == "eddsa" else "ECDH-ES"
    if alg is not None and alg != expected:
        raise OkpError(f"alg {alg!r} does not match {purpose}")
    use = jwk.get("use")
    expected_use = "sig" if purpose == "eddsa" else "enc"
    if use is not None and use != expected_use:
        raise OkpError(f"use {use!r} does not match {purpose}")
    return {"kty": "OKP", "crv": crv, "x": jwk["x"]}


def okp_thumbprint(jwk: object) -> str:
    """RFC 7638 thumbprint: SHA-256 over only {crv, kty, x}."""
    if not isinstance(jwk, dict):
        raise OkpError("JWK must be an object")
    crv = jwk.get("crv")
    curves = {**SIGNING_CURVES, **AGREEMENT_CURVES}
    if jwk.get("kty") != "OKP" or crv not in curves:
        raise OkpError("thumbprint requires an OKP key with a known curve")
    _decode_x(jwk.get("x"), crv, curves[crv])
    required = {"crv": crv, "kty": "OKP", "x": jwk["x"]}
    canonical = json.dumps(required, sort_keys=True, separators=(",", ":"))
    digest = hashlib.sha256(canonical.encode()).digest()
    return base64.urlsafe_b64encode(digest).rstrip(b"=").decode()
