#!/usr/bin/env python3
"""Strict canonical RFC 4648 decoding for security-sensitive tokens (#25935).

Lenient base64/base64url/base32 decoders create token malleability:
the same bytes can be spelled many ways (non-zero trailing pad bits,
missing or excess padding, whitespace, mixed alphabets, lowercase
base32), so string comparison, blocklists, and signature inputs can
disagree about identity.  RFC 4648 section 3.5 notes pad bits must be
zero in a canonical encoding.

These decoders reject every non-canonical spelling instead of
normalising it: non-alphabet characters (including whitespace),
padding anywhere but a correct-length suffix, invalid lengths, and
non-zero pad bits.  ``allow_missing_padding`` exists for the
base64url token profile that omits padding; pad bits are still
checked in that profile.
"""

from __future__ import annotations

import base64
import binascii

_B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
_B64URL = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
_B32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
_B16 = "0123456789ABCDEF"

# Valid unpadded lengths modulo the quantum, per encoding.
_VALID_REMAINDERS = {
    "base64": {0, 2, 3},
    "base64url": {0, 2, 3},
    "base32": {0, 2, 4, 5, 7},
    "base16": {0},
}
_QUANTUM = {"base64": 4, "base64url": 4, "base32": 8, "base16": 2}
_ALPHABETS = {
    "base64": _B64,
    "base64url": _B64URL,
    "base32": _B32,
    "base16": _B16,
}
# (remainder, bits per char, bytes produced) -> pad bits in last char.
_PAD_BITS = {
    ("base64", 2): 4,
    ("base64", 3): 2,
    ("base64url", 2): 4,
    ("base64url", 3): 2,
    ("base32", 2): 2,
    ("base32", 4): 4,
    ("base32", 5): 1,
    ("base32", 7): 3,
}


def _check_pad_bits(encoding: str, body: str) -> None:
    remainder = len(body) % _QUANTUM[encoding]
    pad_bits = _PAD_BITS.get((encoding, remainder), 0)
    if not pad_bits or not body:
        return
    value = _ALPHABETS[encoding].index(body[-1])
    if value & ((1 << pad_bits) - 1):
        raise ValueError(
            f"non-zero trailing pad bits in {encoding} encoding "
            "(RFC 4648 section 3.5)"
        )


def strict_decode(
    text: str,
    encoding: str = "base64url",
    *,
    allow_missing_padding: bool = False,
) -> bytes:
    """Decode ``text`` only if it is the canonical RFC 4648 spelling."""
    if encoding not in _ALPHABETS:
        raise ValueError(f"unsupported encoding: {encoding!r}")
    if not isinstance(text, str) or not text:
        raise ValueError("empty token")
    if any(ch.isspace() for ch in text):
        raise ValueError("whitespace is not part of a canonical encoding")

    alphabet = _ALPHABETS[encoding]
    quantum = _QUANTUM[encoding]

    body = text.rstrip("=")
    padding = len(text) - len(body)
    if "=" in body:
        raise ValueError("padding may only appear as a suffix")
    if encoding == "base16" and padding:
        raise ValueError("base16 has no padding")

    for ch in body:
        if ch not in alphabet:
            raise ValueError(
                f"character {ch!r} is not in the {encoding} alphabet"
            )

    remainder = len(body) % quantum
    if remainder not in _VALID_REMAINDERS[encoding]:
        raise ValueError(
            f"invalid {encoding} length {len(body)} "
            f"(remainder {remainder} cannot encode whole bytes)"
        )
    expected_padding = (quantum - remainder) % quantum
    if padding:
        if padding != expected_padding:
            raise ValueError(
                f"incorrect padding: got {padding}, "
                f"expected {expected_padding}"
            )
        if len(text) % quantum:
            raise ValueError("padded length is not a whole quantum")
    elif expected_padding and not allow_missing_padding:
        raise ValueError("missing required padding")

    _check_pad_bits(encoding, body)

    padded = body + "=" * expected_padding
    try:
        if encoding == "base64":
            return base64.b64decode(padded, validate=True)
        if encoding == "base64url":
            return base64.urlsafe_b64decode(padded)
        if encoding == "base32":
            return base64.b32decode(padded)
        return base64.b16decode(padded)
    except (binascii.Error, ValueError) as exc:  # pragma: no cover
        raise ValueError(f"invalid {encoding} encoding: {exc}") from exc


def is_canonical(
    text: str,
    encoding: str = "base64url",
    *,
    allow_missing_padding: bool = False,
) -> bool:
    try:
        strict_decode(
            text, encoding, allow_missing_padding=allow_missing_padding
        )
    except ValueError:
        return False
    return True


def audit_token(text: str, encoding: str = "base64url") -> list[dict]:
    """Return findings for a token spelling; empty means canonical."""
    try:
        strict_decode(text, encoding, allow_missing_padding=True)
    except ValueError as exc:
        return [
            {
                "severity": "error",
                "code": "non-canonical-encoding",
                "message": str(exc),
            }
        ]
    return []


def main() -> int:
    print("rfc4648-canonical-decode ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
