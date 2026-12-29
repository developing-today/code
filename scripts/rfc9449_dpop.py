#!/usr/bin/env python3
"""RFC 9449 (OAuth 2.0 DPoP) proof-structure conformance checks (#25957).

Pure-stdlib structural validation of a DPoP proof JWT: header checks
(typ=dpop+jwt, asymmetric alg, embedded public jwk with no private
parameters), claim checks (jti/htm/htu/iat), htu query/fragment
stripping, ath access-token binding (SHA-256, base64url), cnf.jkt
thumbprint binding (RFC 7638), iat freshness / jti replay, and the
use_dpop_nonce challenge-retry decision. Signature verification itself
needs the JWK's algorithm implementation and is out of scope here; a
proof that fails these checks must be rejected before/without it.
"""

from __future__ import annotations

import base64
import hashlib
import json
import re
from urllib.parse import urlsplit

ALLOWED_ALGS = {
    "ES256",
    "ES384",
    "ES512",
    "EdDSA",
    "RS256",
    "RS384",
    "RS512",
    "PS256",
    "PS384",
    "PS512",
}
PRIVATE_JWK_PARAMS = {"d", "p", "q", "dp", "dq", "qi", "oth", "k"}
# RFC 7638 required members per kty, in lexicographic order.
THUMBPRINT_MEMBERS = {
    "EC": ("crv", "kty", "x", "y"),
    "RSA": ("e", "kty", "n"),
    "OKP": ("crv", "kty", "x"),
    "oct": ("k", "kty"),
}
_B64URL = re.compile(r"^[A-Za-z0-9_-]*$")


class DpopError(ValueError):
    """A DPoP proof failed a named conformance check."""

    def __init__(self, code: str, detail: str = ""):
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code = code


def b64url_decode(segment: str) -> bytes:
    if not _B64URL.match(segment) or len(segment) % 4 == 1:
        raise DpopError("bad_base64url", segment[:24])
    return base64.urlsafe_b64decode(segment + "=" * (-len(segment) % 4))


def b64url_encode(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def parse_proof(proof: str) -> tuple[dict, dict, bytes]:
    parts = proof.strip().split(".")
    if len(parts) != 3 or not all(parts):
        raise DpopError("not_a_jwt", "expected three non-empty segments")
    try:
        header = json.loads(b64url_decode(parts[0]))
        claims = json.loads(b64url_decode(parts[1]))
    except (ValueError, UnicodeDecodeError) as exc:
        raise DpopError("bad_json_segment", str(exc)) from exc
    if not isinstance(header, dict) or not isinstance(claims, dict):
        raise DpopError("bad_json_segment", "header/claims must be objects")
    return header, claims, b64url_decode(parts[2])


def normalize_htu(url: str) -> str:
    """RFC 9449 htu: scheme/authority/path only, no query or fragment.

    Scheme and host are lower-cased and a default port is dropped so the
    comparison is over the canonical form both sides should produce.
    """
    split = urlsplit(url)
    if split.scheme not in ("http", "https") or not split.hostname:
        raise DpopError("bad_htu", url)
    if split.username or split.password:
        raise DpopError("bad_htu", "userinfo not allowed")
    host = split.hostname.lower()
    port = split.port
    if (split.scheme, port) in (("http", 80), ("https", 443)):
        port = None
    authority = f"[{host}]" if ":" in host else host
    if port is not None:
        authority = f"{authority}:{port}"
    return f"{split.scheme}://{authority}{split.path or '/'}"


def ath_for_token(access_token: str) -> str:
    """ath claim: base64url(SHA-256(ASCII access token)), no padding."""
    return b64url_encode(hashlib.sha256(access_token.encode("ascii")).digest())


def jwk_thumbprint(jwk: dict) -> str:
    """RFC 7638 SHA-256 JWK thumbprint (the cnf.jkt value)."""
    kty = jwk.get("kty")
    members = THUMBPRINT_MEMBERS.get(kty)
    if members is None:
        raise DpopError("bad_jwk", f"unknown kty {kty!r}")
    try:
        canonical = {name: jwk[name] for name in members}
    except KeyError as exc:
        raise DpopError("bad_jwk", f"missing {exc}") from exc
    if not all(isinstance(v, str) for v in canonical.values()):
        raise DpopError("bad_jwk", "thumbprint members must be strings")
    encoded = json.dumps(canonical, separators=(",", ":"), sort_keys=True)
    return b64url_encode(hashlib.sha256(encoded.encode("utf-8")).digest())


def validate_proof(
    proof: str,
    *,
    method: str,
    url: str,
    access_token: str | None = None,
    expected_jkt: str | None = None,
    nonce: str | None = None,
    now: int | None = None,
    max_age: int = 300,
    seen_jti: set[str] | None = None,
) -> dict:
    """Validate a proof for one request; return claims or raise DpopError."""
    header, claims, signature = parse_proof(proof)
    if header.get("typ") != "dpop+jwt":
        raise DpopError("bad_typ", repr(header.get("typ")))
    if header.get("alg") not in ALLOWED_ALGS:
        raise DpopError("bad_alg", repr(header.get("alg")))
    jwk = header.get("jwk")
    if not isinstance(jwk, dict):
        raise DpopError("missing_jwk")
    leaked = PRIVATE_JWK_PARAMS & jwk.keys()
    if leaked:
        raise DpopError("private_jwk", ",".join(sorted(leaked)))
    if not signature:
        raise DpopError("missing_signature")
    for claim in ("jti", "htm", "htu", "iat"):
        if claim not in claims:
            raise DpopError("missing_claim", claim)
    if not isinstance(claims["jti"], str) or not claims["jti"]:
        raise DpopError("bad_jti")
    if seen_jti is not None and claims["jti"] in seen_jti:
        raise DpopError("replayed_jti", claims["jti"])
    if claims["htm"] != method.upper():
        raise DpopError("htm_mismatch", f"{claims['htm']!r} != {method!r}")
    if normalize_htu(str(claims["htu"])) != normalize_htu(url):
        raise DpopError("htu_mismatch", str(claims["htu"]))
    # The htu as sent must itself carry no query/fragment (RFC 9449 4.2).
    sent = urlsplit(str(claims["htu"]))
    if sent.query or sent.fragment:
        raise DpopError("htu_not_stripped", str(claims["htu"]))
    if not isinstance(claims["iat"], (int, float)) or isinstance(claims["iat"], bool):
        raise DpopError("bad_iat")
    if now is not None and abs(now - claims["iat"]) > max_age:
        raise DpopError("stale_iat", f"iat={claims['iat']} now={now}")
    if access_token is not None:
        if claims.get("ath") != ath_for_token(access_token):
            raise DpopError("ath_mismatch")
    elif "ath" in claims:
        raise DpopError("unexpected_ath")
    if nonce is not None and claims.get("nonce") != nonce:
        raise DpopError("nonce_mismatch")
    if expected_jkt is not None and jwk_thumbprint(jwk) != expected_jkt:
        raise DpopError("jkt_mismatch")
    if seen_jti is not None:
        seen_jti.add(claims["jti"])
    return claims


def nonce_retry_decision(status: int, headers: dict) -> str | None:
    """Return the DPoP-Nonce to retry with, or None (RFC 9449 8/9).

    A resource server answers 401 with WWW-Authenticate: DPoP
    error="use_dpop_nonce" plus a DPoP-Nonce header; an authorization
    server answers 400 with error use_dpop_nonce in the JSON body,
    surfaced here as an ``error`` pseudo-header by the caller.
    """
    lowered = {k.lower(): v for k, v in headers.items()}
    nonce = lowered.get("dpop-nonce")
    if not nonce:
        return None
    challenge = lowered.get("www-authenticate", "")
    if status == 401 and "use_dpop_nonce" in challenge:
        return nonce
    if status == 400 and lowered.get("error") == "use_dpop_nonce":
        return nonce
    return None
