#!/usr/bin/env python3
"""Strict HTTP Basic authentication parsing (RFC 7617) (#27220).

Basic credentials are only safe under a tight profile:

* challenges advertise ``charset="UTF-8"`` so clients encode the
  user-id/password as UTF-8 before Base64;
* user-ids never contain ``:`` (it is the field separator) or control
  characters;
* the Base64 payload is canonical and decodes as strict UTF-8;
* the scheme is refused over cleartext transport (loopback excepted
  only when the caller explicitly allows it for local development).
"""

from __future__ import annotations

import base64
import binascii
import sys


def _has_control(text):
    return any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in text)


def build_challenge(realm):
    """Build a WWW-Authenticate Basic challenge with UTF-8 charset."""
    if not isinstance(realm, str) or not realm:
        raise ValueError("realm must be a non-empty string")
    if _has_control(realm) or '"' in realm or "\\" in realm:
        raise ValueError("realm contains characters unsafe in a challenge")
    return 'Basic realm="{}", charset="UTF-8"'.format(realm)


def parse_challenge(value):
    """Parse and validate a Basic challenge; return its parameters."""
    if not isinstance(value, str):
        raise ValueError("challenge must be a string")
    scheme, _, rest = value.partition(" ")
    if scheme.lower() != "basic":
        raise ValueError("challenge scheme {!r} is not Basic".format(scheme))
    params = {}
    for part in rest.split(","):
        part = part.strip()
        if not part:
            continue
        name, sep, raw = part.partition("=")
        if not sep:
            raise ValueError("challenge parameter {!r} has no value".format(part))
        name = name.strip().lower()
        raw = raw.strip()
        if raw.startswith('"') and raw.endswith('"') and len(raw) >= 2:
            raw = raw[1:-1]
        if name in params:
            raise ValueError("duplicate challenge parameter {!r}".format(name))
        params[name] = raw
    charset = params.get("charset")
    if charset is None:
        raise ValueError('Basic challenge must advertise charset="UTF-8"')
    if charset.upper() != "UTF-8":
        raise ValueError(
            "Basic challenge charset {!r} is not UTF-8".format(charset)
        )
    return params


def encode_credentials(user_id, password):
    """Encode a user-id/password pair as a Basic authorization value."""
    if not isinstance(user_id, str) or not user_id:
        raise ValueError("user-id must be a non-empty string")
    if ":" in user_id:
        raise ValueError("user-id must not contain ':'")
    if _has_control(user_id):
        raise ValueError("user-id must not contain control characters")
    if not isinstance(password, str):
        raise ValueError("password must be a string")
    if _has_control(password):
        raise ValueError("password must not contain control characters")
    raw = "{}:{}".format(user_id, password).encode("utf-8")
    return "Basic " + base64.b64encode(raw).decode("ascii")


def parse_authorization(value, transport="https", allow_loopback_http=False):
    """Parse a Basic authorization value into (user_id, password)."""
    if transport != "https" and not (
        transport == "http-loopback" and allow_loopback_http
    ):
        raise ValueError(
            "Basic credentials require TLS transport; refused over "
            "{!r}".format(transport)
        )
    if not isinstance(value, str):
        raise ValueError("authorization value must be a string")
    scheme, sep, payload = value.partition(" ")
    if not sep or scheme.lower() != "basic":
        raise ValueError("authorization scheme is not Basic")
    payload = payload.strip()
    if not payload or any(ch.isspace() for ch in payload):
        raise ValueError("Basic payload must be a single Base64 token")
    try:
        decoded = base64.b64decode(payload, validate=True)
    except (binascii.Error, ValueError):
        raise ValueError("Basic payload is not valid Base64")
    if base64.b64encode(decoded).decode("ascii") != payload:
        raise ValueError("Basic payload is not canonical Base64")
    try:
        text = decoded.decode("utf-8", errors="strict")
    except UnicodeDecodeError:
        raise ValueError("Basic credentials are not valid UTF-8")
    user_id, sep, password = text.partition(":")
    if not sep:
        raise ValueError("Basic credentials have no ':' separator")
    if not user_id:
        raise ValueError("Basic user-id must not be empty")
    if _has_control(user_id) or _has_control(password):
        raise ValueError("Basic credentials contain control characters")
    return user_id, password


def _self_check():
    assert parse_challenge(build_challenge("fleet"))["charset"] == "UTF-8"
    value = encode_credentials("drewry", "p:a:ss")
    assert parse_authorization(value) == ("drewry", "p:a:ss")
    print("http_basic_auth_strict self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
