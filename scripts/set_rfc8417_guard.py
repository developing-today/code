#!/usr/bin/env python3
"""RFC 8417 Security Event Token (SET) guardrails — issue #27270.

A SET is a JWT-shaped token that must never be accepted as (or
confused with) an authentication JWT, and vice versa. Validation
therefore pins the explicit type (typ=secevent+jwt, RFC 8417 section
2.3), requires the events claim, and checks iss/aud/iat/jti before
any event is acted on. Signature verification itself stays with the
caller's JOSE stack; this guards the claim shape around it.
"""

from __future__ import annotations

from dataclasses import dataclass

SET_TYP = "secevent+jwt"
MAX_CLOCK_SKEW = 300


class SetError(ValueError):
    pass


@dataclass(frozen=True)
class ValidatedSet:
    issuer: str
    audience: tuple[str, ...]
    jwt_id: str
    issued_at: int
    event_types: tuple[str, ...]


def validate_set(
    header: dict,
    payload: dict,
    *,
    expected_issuer: str,
    expected_audience: str,
    now: int,
    max_skew: int = MAX_CLOCK_SKEW,
) -> ValidatedSet:
    typ = header.get("typ")
    if not isinstance(typ, str) or typ.lower() != SET_TYP:
        raise SetError(
            f"typ must be {SET_TYP!r} (got {typ!r}); refusing JWT/SET confusion"
        )
    alg = header.get("alg")
    if not isinstance(alg, str) or alg.lower() == "none":
        raise SetError("alg must be a real signature algorithm, not none")

    iss = payload.get("iss")
    if iss != expected_issuer:
        raise SetError("iss does not match the expected transmitter")
    aud = payload.get("aud")
    audiences = (
        (aud,) if isinstance(aud, str) else tuple(aud) if isinstance(aud, list) else ()
    )
    if not audiences or not all(isinstance(a, str) for a in audiences):
        raise SetError("aud must be a string or list of strings")
    if expected_audience not in audiences:
        raise SetError("aud does not include this receiver")

    iat = payload.get("iat")
    if not isinstance(iat, int) or isinstance(iat, bool):
        raise SetError("iat is required and must be a NumericDate")
    if iat > now + max_skew:
        raise SetError("iat is in the future beyond clock skew")
    exp = payload.get("exp")
    if exp is not None and (not isinstance(exp, int) or exp <= now - max_skew):
        raise SetError("SET is expired")

    jti = payload.get("jti")
    if not isinstance(jti, str) or not jti:
        raise SetError("jti is required (replay detection)")

    events = payload.get("events")
    if not isinstance(events, dict) or not events:
        raise SetError("events claim is required and must be a non-empty object")
    for uri, claims in events.items():
        if not isinstance(uri, str) or "://" not in uri and not uri.startswith("urn:"):
            raise SetError(f"event type {uri!r} is not a URI")
        if not isinstance(claims, dict):
            raise SetError(f"event {uri!r} claims must be an object")

    if "sub" not in payload and "sub_id" not in payload:
        raise SetError("a subject identifier (sub or sub_id) is required")
    sub_id = payload.get("sub_id")
    if sub_id is not None and (not isinstance(sub_id, dict) or "format" not in sub_id):
        raise SetError("sub_id must be an object with a format member")
    txn = payload.get("txn")
    if txn is not None and not isinstance(txn, str):
        raise SetError("txn must be a string when present")

    return ValidatedSet(iss, audiences, jti, iat, tuple(sorted(events)))


def _self_check() -> None:
    header = {"typ": "secevent+jwt", "alg": "RS256"}
    payload = {
        "iss": "https://idp.example.com",
        "aud": "https://rp.example.com",
        "iat": 1000,
        "jti": "abc-1",
        "sub": "user-42",
        "events": {
            "https://schemas.openid.net/secevent/risc/event-type/account-credential-change-required": {}
        },
    }
    v = validate_set(
        header,
        payload,
        expected_issuer="https://idp.example.com",
        expected_audience="https://rp.example.com",
        now=1100,
    )
    assert v.jwt_id == "abc-1" and len(v.event_types) == 1
    try:
        validate_set(
            {"typ": "JWT", "alg": "RS256"},
            payload,
            expected_issuer="https://idp.example.com",
            expected_audience="https://rp.example.com",
            now=1100,
        )
    except SetError:
        pass
    else:
        raise AssertionError("plain JWT typ must be refused")
    print("set_rfc8417_guard: ok")


if __name__ == "__main__":
    _self_check()
