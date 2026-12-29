#!/usr/bin/env python3
"""RFC 7951 (YANG JSON encoding) round-trip conformance helpers (#27129).

Rules pinned here, from RFC 7951 section 6:
- int64/uint64 and decimal64 values are encoded as JSON strings, never
  numbers (a JSON number cannot represent the full 64-bit range).
- An empty leaf (type empty) is encoded as [null], exactly.
- binary is standard Base64 (RFC 4648 alphabet with padding), not
  base64url.
- identityref values carry a module-name prefix ("module:identity");
  the prefix is required when the identity is defined in a different
  module than the leaf, and the local name must be a valid identifier.
"""

import base64
import binascii
import re
import sys

INT64_MIN, INT64_MAX = -(2**63), 2**63 - 1
UINT64_MIN, UINT64_MAX = 0, 2**64 - 1
_IDENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_.\-]*$")
_DECIMAL = re.compile(r"^-?(0|[1-9][0-9]*)(\.[0-9]+)?$")


def encode_int64(value):
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError("int64 value must be an int")
    if not INT64_MIN <= value <= INT64_MAX:
        raise ValueError("int64 out of range")
    return str(value)


def decode_int64(encoded):
    if not isinstance(encoded, str):
        raise ValueError("int64 must be a JSON string, not a number")
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)", encoded):
        raise ValueError("int64 string is not canonical decimal")
    value = int(encoded)
    if not INT64_MIN <= value <= INT64_MAX:
        raise ValueError("int64 out of range")
    return value


def encode_uint64(value):
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError("uint64 value must be an int")
    if not UINT64_MIN <= value <= UINT64_MAX:
        raise ValueError("uint64 out of range")
    return str(value)


def decode_uint64(encoded):
    if not isinstance(encoded, str):
        raise ValueError("uint64 must be a JSON string, not a number")
    if not re.fullmatch(r"0|[1-9][0-9]*", encoded):
        raise ValueError("uint64 string is not canonical decimal")
    value = int(encoded)
    if value > UINT64_MAX:
        raise ValueError("uint64 out of range")
    return value


def encode_decimal64(value, fraction_digits):
    """value is a string in decimal notation; validate and canonicalize
    to exactly fraction_digits fractional digits (RFC 7951 6.3)."""
    if not 1 <= fraction_digits <= 18:
        raise ValueError("fraction-digits must be 1..18")
    if not isinstance(value, str) or not _DECIMAL.fullmatch(value):
        raise ValueError("decimal64 must be a JSON string in decimal notation")
    neg = value.startswith("-")
    body = value[1:] if neg else value
    whole, _, frac = body.partition(".")
    if len(frac) > fraction_digits:
        raise ValueError("decimal64 has more fractional digits than declared")
    frac = frac.ljust(fraction_digits, "0")
    if whole == "0" and set(frac) <= {"0"}:
        neg = False  # no negative zero
    return ("-" if neg else "") + whole + "." + frac


def decode_decimal64(encoded, fraction_digits):
    return encode_decimal64(encoded, fraction_digits)


def encode_empty():
    return [None]


def decode_empty(encoded):
    if encoded != [None]:
        raise ValueError("empty leaf must be encoded as [null]")
    return True


def encode_binary(raw):
    if not isinstance(raw, (bytes, bytearray)):
        raise ValueError("binary value must be bytes")
    return base64.b64encode(bytes(raw)).decode("ascii")


def decode_binary(encoded):
    if not isinstance(encoded, str):
        raise ValueError("binary must be a Base64 JSON string")
    if "-" in encoded or "_" in encoded:
        raise ValueError("binary uses standard Base64, not base64url")
    try:
        raw = base64.b64decode(encoded, validate=True)
    except (binascii.Error, ValueError) as exc:
        raise ValueError(f"invalid Base64: {exc}") from exc
    if encode_binary(raw) != encoded:
        raise ValueError("binary Base64 is not canonical (padding/whitespace)")
    return raw


def encode_identityref(module, identity, leaf_module):
    if not _IDENT.fullmatch(identity):
        raise ValueError("identity name is not a valid YANG identifier")
    if module != leaf_module:
        if not _IDENT.fullmatch(module):
            raise ValueError("module name is not a valid YANG identifier")
        return f"{module}:{identity}"
    return identity


def decode_identityref(encoded, leaf_module):
    if not isinstance(encoded, str) or not encoded:
        raise ValueError("identityref must be a non-empty JSON string")
    if ":" in encoded:
        module, _, identity = encoded.partition(":")
        if not _IDENT.fullmatch(module) or not _IDENT.fullmatch(identity):
            raise ValueError("identityref prefix/name is not a valid identifier")
        return module, identity
    if not _IDENT.fullmatch(encoded):
        raise ValueError("identityref name is not a valid identifier")
    return leaf_module, encoded


def round_trip_vectors():
    """Canonical conformance vectors: (kind, native, encoded)."""
    return [
        ("int64", INT64_MIN, str(INT64_MIN)),
        ("int64", INT64_MAX, str(INT64_MAX)),
        ("uint64", UINT64_MAX, str(UINT64_MAX)),
        ("decimal64", ("-12.5", 2), "-12.50"),
        ("empty", True, [None]),
        ("binary", b"\xfb\xff", "+/8="),
        ("identityref", ("other-mod", "my-id", "leaf-mod"), "other-mod:my-id"),
        ("identityref", ("leaf-mod", "my-id", "leaf-mod"), "my-id"),
    ]


def check_vectors():
    for kind, native, encoded in round_trip_vectors():
        if kind == "int64":
            assert encode_int64(native) == encoded
            assert decode_int64(encoded) == native
        elif kind == "uint64":
            assert encode_uint64(native) == encoded
            assert decode_uint64(encoded) == native
        elif kind == "decimal64":
            assert encode_decimal64(*native) == encoded
            assert decode_decimal64(encoded, native[1]) == encoded
        elif kind == "empty":
            assert encode_empty() == encoded and decode_empty(encoded)
        elif kind == "binary":
            assert encode_binary(native) == encoded
            assert decode_binary(encoded) == native
        elif kind == "identityref":
            assert encode_identityref(*native) == encoded
            module, identity = decode_identityref(encoded, native[2])
            assert (module, identity) == (native[0], native[1])
    return True


def main():
    check_vectors()
    print("yang_json_rfc7951: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
