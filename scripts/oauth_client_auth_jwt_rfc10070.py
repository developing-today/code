#!/usr/bin/env python3
"""OAuth 2.0 JWT client-authentication policy, RFC 10070 (#27209).

For ``private_key_jwt`` (including pushed authorization requests,
PAR), the client assertion's audience is the authorization server's
*issuer identifier* as the sole ``aud`` value -- not the token or PAR
endpoint URL, and never a multi-valued array. Outgoing assertions
carry the explicit ``typ: client-authentication+jwt`` header so they
cannot be confused with JWT bearer grants (RFC 7523), whose audience
and typing rules are validated separately here.
"""
import sys

CLIENT_AUTH_TYP = "client-authentication+jwt"
MAX_LIFETIME_S = 300

# Endpoint path suffixes that must never appear as a client-auth aud:
# RFC 10070 replaces endpoint-URL audiences with the issuer id.
_ENDPOINT_SUFFIXES = ("/token", "/par", "/pushed_authorization_request",
                      "/authorize", "/revoke", "/introspect")


def build_client_assertion(issuer, client_id, jti, iat, lifetime=120):
    """Return (header, claims) for an outgoing client assertion."""
    if not isinstance(issuer, str) or not issuer.startswith("https://"):
        raise ValueError("issuer must be an https issuer identifier")
    if not isinstance(client_id, str) or not client_id:
        raise ValueError("client_id must be a non-empty string")
    if not isinstance(jti, str) or not jti:
        raise ValueError("jti must be a non-empty unique string")
    if isinstance(lifetime, bool) or not isinstance(lifetime, int) \
            or not 1 <= lifetime <= MAX_LIFETIME_S:
        raise ValueError(f"lifetime must be within [1, {MAX_LIFETIME_S}]s")
    header = {"typ": CLIENT_AUTH_TYP, "alg": "RS256"}
    claims = {
        "iss": client_id,
        "sub": client_id,
        "aud": issuer,  # sole value, a string, never an array
        "jti": jti,
        "iat": iat,
        "exp": iat + lifetime,
    }
    return header, claims


def _check_aud_issuer(claims, issuer):
    errors = []
    aud = claims.get("aud")
    if aud is None:
        return ["aud is required"]
    if isinstance(aud, list):
        errors.append(
            "aud must be the sole issuer identifier as a string, "
            "not an array (multi-valued aud rejected)")
        return errors
    if not isinstance(aud, str):
        return ["aud must be a string"]
    if aud != issuer:
        if any(aud.rstrip("/").endswith(s) for s in _ENDPOINT_SUFFIXES):
            errors.append(
                f"aud {aud!r} is an endpoint URL; RFC 10070 requires "
                f"the issuer identifier {issuer!r}")
        else:
            errors.append(f"aud {aud!r} != issuer identifier {issuer!r}")
    return errors


def validate_client_auth(header, claims, issuer, client_id, now,
                         context="token"):
    """Validate a private_key_jwt client assertion. Returns errors.

    ``context`` is 'token' or 'par'; the audience rule is identical
    for both (issuer id, never the PAR endpoint URL).
    """
    if context not in ("token", "par"):
        raise ValueError(f"unknown context: {context!r}")
    errors = []
    typ = header.get("typ")
    if typ != CLIENT_AUTH_TYP:
        errors.append(
            f"typ must be {CLIENT_AUTH_TYP!r} (explicit typing), "
            f"got {typ!r}")
    alg = header.get("alg")
    if alg in (None, "none") or (isinstance(alg, str)
                                 and alg.startswith("HS")):
        errors.append(
            f"alg {alg!r} rejected: client assertions use asymmetric "
            "signatures, never none/HMAC shared secrets")
    errors += _check_aud_issuer(claims, issuer)
    if claims.get("iss") != client_id:
        errors.append("iss must be the client_id")
    if claims.get("sub") != client_id:
        errors.append("sub must be the client_id")
    if not claims.get("jti"):
        errors.append("jti is required (replay detection)")
    iat, exp = claims.get("iat"), claims.get("exp")
    if not isinstance(iat, int) or not isinstance(exp, int):
        errors.append("iat and exp must be integer NumericDates")
    else:
        if exp <= iat:
            errors.append("exp must be after iat")
        if exp - iat > MAX_LIFETIME_S:
            errors.append(
                f"assertion lifetime {exp - iat}s exceeds "
                f"{MAX_LIFETIME_S}s")
        if now >= exp:
            errors.append("assertion is expired")
        if iat > now + 60:
            errors.append("iat is implausibly in the future")
    return errors


def validate_bearer_grant(header, claims, expected_audiences, now):
    """Validate a JWT bearer grant (RFC 7523) -- kept separate.

    Bearer grants may carry resource audiences (string or array
    intersecting the expected set); a client-authentication typ here
    means the two assertion kinds are being confused and is refused.
    """
    errors = []
    if header.get("typ") == CLIENT_AUTH_TYP:
        errors.append(
            "client-authentication+jwt presented as a bearer grant; "
            "the two assertion kinds must not be interchanged")
    if header.get("alg") in (None, "none"):
        errors.append("alg none rejected")
    aud = claims.get("aud")
    values = aud if isinstance(aud, list) else [aud]
    if not aud or not any(v in expected_audiences for v in values):
        errors.append(
            f"bearer aud {aud!r} does not include an expected audience")
    exp = claims.get("exp")
    if not isinstance(exp, int) or now >= exp:
        errors.append("bearer grant is expired or lacks exp")
    if not claims.get("iss"):
        errors.append("iss is required")
    return errors


def _self_check():
    header, claims = build_client_assertion(
        "https://as.example.com", "client-1", "jti-1", 1000)
    assert validate_client_auth(header, claims, "https://as.example.com",
                                "client-1", 1010) == []
    assert validate_client_auth(header, claims, "https://as.example.com",
                                "client-1", 1010, context="par") == []
    bad = dict(claims, aud=["https://as.example.com"])
    assert validate_client_auth(header, bad, "https://as.example.com",
                                "client-1", 1010)
    bad = dict(claims, aud="https://as.example.com/token")
    assert validate_client_auth(header, bad, "https://as.example.com",
                                "client-1", 1010)
    assert validate_bearer_grant(header, claims,
                                 {"https://as.example.com"}, 1010)
    print("oauth_client_auth_jwt_rfc10070: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
