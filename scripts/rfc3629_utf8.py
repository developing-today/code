"""RFC 3629 UTF-8: strict validator/encoder conformance helper.

Covers developing-today/code#27318: boundary invalid sequences from the
RFC 3629 section 4 well-formed table -- overlong forms (C0/C1 leads,
E0 with a low second byte, F0 with a low second byte), UTF-16
surrogates (ED A0..ED BF), code points above U+10FFFF (F4 90.., F5..FF
leads), truncated sequences, and stray continuation bytes -- plus the
valid boundary sequences on each side of those fences.

Stdlib only; deliberately does not delegate to ``bytes.decode`` so the
rejection reason and offset are reported per sequence.
"""

from __future__ import annotations

MAX_CODEPOINT = 0x10FFFF


class Utf8Error(ValueError):
    """Invalid UTF-8, with the byte offset and a stable reason tag."""

    def __init__(self, offset: int, reason: str) -> None:
        super().__init__(f"invalid UTF-8 at offset {offset}: {reason}")
        self.offset = offset
        self.reason = reason


# (lead range, total length, second-byte range, reason when second byte
# is a continuation byte but outside that range)
_TABLE = (
    (0xC2, 0xDF, 2, 0x80, 0xBF, "invalid-continuation"),
    (0xE0, 0xE0, 3, 0xA0, 0xBF, "overlong"),
    (0xE1, 0xEC, 3, 0x80, 0xBF, "invalid-continuation"),
    (0xED, 0xED, 3, 0x80, 0x9F, "surrogate"),
    (0xEE, 0xEF, 3, 0x80, 0xBF, "invalid-continuation"),
    (0xF0, 0xF0, 4, 0x90, 0xBF, "overlong"),
    (0xF1, 0xF3, 4, 0x80, 0xBF, "invalid-continuation"),
    (0xF4, 0xF4, 4, 0x80, 0x8F, "out-of-range"),
)


def decode_first(data: bytes, offset: int = 0) -> tuple[int, int]:
    """Decode one code point at ``offset``; return (codepoint, length)."""
    if offset >= len(data):
        raise Utf8Error(offset, "truncated")
    lead = data[offset]
    if lead < 0x80:
        return lead, 1
    if lead < 0xC2:
        # 0x80..0xBF stray continuation; 0xC0/0xC1 only ever overlong.
        reason = "overlong" if lead >= 0xC0 else "invalid-continuation"
        raise Utf8Error(offset, reason)
    if lead > 0xF4:
        raise Utf8Error(offset, "out-of-range")
    for lo, hi, length, second_lo, second_hi, reason in _TABLE:
        if lo <= lead <= hi:
            break
    else:  # pragma: no cover - table covers C2..F4 exhaustively
        raise Utf8Error(offset, "invalid-lead")
    if offset + length > len(data):
        raise Utf8Error(offset, "truncated")
    second = data[offset + 1]
    if not 0x80 <= second <= 0xBF:
        raise Utf8Error(offset + 1, "invalid-continuation")
    if not second_lo <= second <= second_hi:
        raise Utf8Error(offset, reason)
    codepoint = lead & (0x7F >> length)
    for i in range(1, length):
        cont = data[offset + i]
        if not 0x80 <= cont <= 0xBF:
            raise Utf8Error(offset + i, "invalid-continuation")
        codepoint = (codepoint << 6) | (cont & 0x3F)
    return codepoint, length


def validate_utf8(data: bytes) -> list[int]:
    """Return the code points of ``data`` or raise Utf8Error."""
    codepoints: list[int] = []
    offset = 0
    while offset < len(data):
        codepoint, length = decode_first(data, offset)
        codepoints.append(codepoint)
        offset += length
    return codepoints


def encode_codepoint(codepoint: int) -> bytes:
    """Encode one scalar value; surrogates and >U+10FFFF are refused."""
    if codepoint < 0 or codepoint > MAX_CODEPOINT:
        raise Utf8Error(0, "out-of-range")
    if 0xD800 <= codepoint <= 0xDFFF:
        raise Utf8Error(0, "surrogate")
    if codepoint < 0x80:
        return bytes([codepoint])
    if codepoint < 0x800:
        return bytes([0xC0 | (codepoint >> 6), 0x80 | (codepoint & 0x3F)])
    if codepoint < 0x10000:
        return bytes(
            [
                0xE0 | (codepoint >> 12),
                0x80 | ((codepoint >> 6) & 0x3F),
                0x80 | (codepoint & 0x3F),
            ]
        )
    return bytes(
        [
            0xF0 | (codepoint >> 18),
            0x80 | ((codepoint >> 12) & 0x3F),
            0x80 | ((codepoint >> 6) & 0x3F),
            0x80 | (codepoint & 0x3F),
        ]
    )
