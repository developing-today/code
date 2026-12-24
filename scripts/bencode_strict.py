#!/usr/bin/env python3
"""Strict canonical Bencode decoder/encoder (BEP 3) — issue #25661.

Rejects non-canonical forms a lenient decoder would silently accept:
negative zero and leading-zero integers, leading-zero string lengths,
unsorted or duplicate dictionary keys, non-string dictionary keys,
trailing bytes after the top-level value, and nesting past a depth cap.
Encoding is canonical: dictionary keys are emitted in raw byte order.
"""

from __future__ import annotations

MAX_DEPTH = 100


class BencodeError(ValueError):
    pass


def _parse_int(data: bytes, pos: int) -> tuple[int, int]:
    end = data.find(b"e", pos)
    if end < 0:
        raise BencodeError("unterminated integer")
    raw = data[pos + 1 : end]
    if not raw:
        raise BencodeError("empty integer")
    if raw == b"-0":
        raise BencodeError("negative zero is not canonical")
    digits = raw[1:] if raw[:1] == b"-" else raw
    if not digits.isdigit():
        raise BencodeError(f"invalid integer {raw!r}")
    if len(digits) > 1 and digits[:1] == b"0":
        raise BencodeError("leading-zero integer is not canonical")
    if raw[:1] == b"-" and digits == b"0":
        raise BencodeError("negative zero is not canonical")
    return int(raw), end + 1


def _parse_string(data: bytes, pos: int) -> tuple[bytes, int]:
    colon = data.find(b":", pos)
    if colon < 0:
        raise BencodeError("unterminated string length")
    raw = data[pos:colon]
    if not raw.isdigit():
        raise BencodeError(f"invalid string length {raw!r}")
    if len(raw) > 1 and raw[:1] == b"0":
        raise BencodeError("leading-zero string length is not canonical")
    length = int(raw)
    start = colon + 1
    end = start + length
    if end > len(data):
        raise BencodeError("string overruns input")
    return data[start:end], end


def _parse(data: bytes, pos: int, depth: int):
    if depth > MAX_DEPTH:
        raise BencodeError(f"nesting deeper than {MAX_DEPTH}")
    if pos >= len(data):
        raise BencodeError("unexpected end of input")
    token = data[pos : pos + 1]
    if token == b"i":
        return _parse_int(data, pos)
    if token.isdigit():
        return _parse_string(data, pos)
    if token == b"l":
        items, pos = [], pos + 1
        while True:
            if pos >= len(data):
                raise BencodeError("unterminated list")
            if data[pos : pos + 1] == b"e":
                return items, pos + 1
            value, pos = _parse(data, pos, depth + 1)
            items.append(value)
    if token == b"d":
        result: dict[bytes, object] = {}
        pos += 1
        previous: bytes | None = None
        while True:
            if pos >= len(data):
                raise BencodeError("unterminated dictionary")
            if data[pos : pos + 1] == b"e":
                return result, pos + 1
            if not data[pos : pos + 1].isdigit():
                raise BencodeError("dictionary key is not a string")
            key, pos = _parse_string(data, pos)
            if previous is not None:
                if key == previous:
                    raise BencodeError(f"duplicate dictionary key {key!r}")
                if key < previous:
                    raise BencodeError("dictionary keys are not sorted")
            previous = key
            value, pos = _parse(data, pos, depth + 1)
            result[key] = value
    raise BencodeError(f"invalid token {token!r} at {pos}")


def decode(data: bytes):
    """Decode exactly one canonical Bencode value; trailing bytes reject."""
    if not isinstance(data, (bytes, bytearray)):
        raise BencodeError("input must be bytes")
    value, pos = _parse(bytes(data), 0, 0)
    if pos != len(data):
        raise BencodeError("trailing bytes after top-level value")
    return value


def encode(value) -> bytes:
    if isinstance(value, bool):
        raise BencodeError("bool is not a Bencode integer")
    if isinstance(value, int):
        return b"i" + str(value).encode() + b"e"
    if isinstance(value, (bytes, bytearray)):
        raw = bytes(value)
        return str(len(raw)).encode() + b":" + raw
    if isinstance(value, str):
        return encode(value.encode())
    if isinstance(value, (list, tuple)):
        return b"l" + b"".join(encode(v) for v in value) + b"e"
    if isinstance(value, dict):
        parts = [b"d"]
        for key in sorted(
            value, key=lambda k: k.encode() if isinstance(k, str) else bytes(k)
        ):
            parts.append(encode(key))
            parts.append(encode(value[key]))
        parts.append(b"e")
        return b"".join(parts)
    raise BencodeError(f"cannot encode {type(value).__name__}")


# Negative corpus named by the issue, plus canonical positives.
NEGATIVE_VECTORS = [
    b"i-0e",
    b"i03e",
    b"i-e",
    b"ie",
    b"03:abc",
    b"d1:bi1e1:ai2ee",
    b"d1:ai1e1:ai2ee",
    b"i1etrailing",
    b"l" * (MAX_DEPTH + 2) + b"e" * (MAX_DEPTH + 2),
    b"di1ei2ee",
    b"5:abc",
    b"l1:a",
    b"d1:a",
]
POSITIVE_VECTORS = [
    b"i0e",
    b"i-3e",
    b"0:",
    b"4:spam",
    b"l4:spam4:eggse",
    b"d3:cow3:moo4:spam4:eggse",
    b"le",
    b"de",
]


def main() -> int:
    for vector in POSITIVE_VECTORS:
        assert encode(decode(vector)) == vector, vector
    for vector in NEGATIVE_VECTORS:
        try:
            decode(vector)
        except BencodeError:
            continue
        raise AssertionError(f"accepted non-canonical {vector!r}")
    print(
        f"bencode_strict ok: {len(POSITIVE_VECTORS)} positive, "
        f"{len(NEGATIVE_VECTORS)} negative vectors"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
