#!/usr/bin/env python3
"""ASN.1 PER length-determinant boundary guard (#25828).

X.691 (UPER/APER/CPER) length determinants: lengths 0..127 use one
octet; 128..16383 use two octets (10xxxxxx xxxxxxxx, 14 bits);
16384 and above use fragmentation -- a header octet 0xC1..0xC4
announcing 1..4 fragments of exactly 16384 elements each, followed
by a fresh length determinant for the remainder (recursively
fragmented if needed). 0xC0 and 0xC5..0xFF are reserved. The
16K/64K boundaries (16383, 16384, 65535, 65536) are where decoders
break: off-by-one fragment counts, remainder read as fragment, or
unbounded allocation from an unchecked determinant. This module
pins the boundary vectors, round-trips encode/decode, plans
fragmentation without materializing, and guards PER-visible schema
range constraints against unversioned edits outside extension
markers (a tightened range silently changes the wire encoding).
"""

import sys

__all__ = [
    "encode_length",
    "decode_length",
    "fragment_plan",
    "boundary_vectors",
    "audit_schema_change",
    "FRAGMENT",
]

FRAGMENT = 16384
_MAX_FRAGMENTS_PER_HEADER = 4


def encode_length(n):
    """Canonical PER length determinant octets for n elements."""
    if not isinstance(n, int) or isinstance(n, bool) or n < 0:
        raise ValueError(f"length must be a non-negative int: {n!r}")
    if n < 128:
        return bytes([n])
    if n < FRAGMENT:
        return bytes([0x80 | (n >> 8), n & 0xFF])
    fragments = min(n // FRAGMENT, _MAX_FRAGMENTS_PER_HEADER)
    remainder = n - fragments * FRAGMENT
    return bytes([0xC0 | fragments]) + encode_length(remainder)


def decode_length(data, offset=0):
    """(length, next_offset) from a PER length determinant.

    Fragment headers accumulate; reserved headers and truncated
    determinants are refused rather than guessed.
    """
    total = 0
    pos = offset
    while True:
        if pos >= len(data):
            raise ValueError("truncated PER length determinant")
        first = data[pos]
        pos += 1
        if first < 0x80:
            return total + first, pos
        if first < 0xC0:
            if pos >= len(data):
                raise ValueError("truncated two-octet PER length")
            return total + (((first & 0x3F) << 8) | data[pos]), pos + 1
        if 0xC1 <= first <= 0xC4:
            total += (first & 0x3F) * FRAGMENT
            continue
        raise ValueError(
            f"reserved PER length header 0x{first:02X} "
            "(only 0xC1..0xC4 fragmentation is defined)"
        )


def fragment_plan(n):
    """Chunk sizes a fragmented encoding carries, in order.

    Every chunk except the last is exactly 16384; a length that is
    an exact multiple ends with a zero remainder determinant, never
    a short final fragment masquerading as a full one.
    """
    if not isinstance(n, int) or isinstance(n, bool) or n < 0:
        raise ValueError(f"length must be a non-negative int: {n!r}")
    chunks = []
    remaining = n
    while remaining >= FRAGMENT:
        take = min(remaining // FRAGMENT, _MAX_FRAGMENTS_PER_HEADER) * FRAGMENT
        # Leave a remainder determinant even on exact multiples.
        chunks.extend([FRAGMENT] * (take // FRAGMENT))
        remaining -= take
    chunks.append(remaining)
    return chunks


def boundary_vectors():
    """The pinned 16K/64K boundary vectors: n -> determinant hex."""
    return {
        n: encode_length(n).hex()
        for n in (127, 128, 16383, 16384, 16385, 32768, 49152, 65535, 65536, 65537)
    }


def audit_schema_change(old, new):
    """Findings for a PER-visible schema edit.

    old/new map type name -> {"range": (lo, hi) or None,
    "extension": bool, "versioned": bool}. Changing a range
    constraint changes the constrained-whole-number encoding width;
    outside extension markers and without a version bump that is a
    silent wire break.
    """
    findings = []
    for name, spec in sorted(new.items()):
        prev = old.get(name)
        if prev is None:
            continue
        if prev.get("range") != spec.get("range"):
            if not spec.get("extension") and not spec.get("versioned"):
                findings.append(
                    f"{name}: PER-visible range {prev.get('range')} -> "
                    f"{spec.get('range')} outside extension markers "
                    "and unversioned: encoding width changes silently"
                )
            lo_hi = spec.get("range")
            if lo_hi is not None and lo_hi[0] > lo_hi[1]:
                findings.append(f"{name}: empty range {lo_hi}")
    for name in sorted(old):
        if name not in new:
            findings.append(
                f"{name}: type removed; PER peers with the old schema "
                "will misdecode (deprecate via extension instead)"
            )
    return findings


def _self_check():
    for n, hexed in boundary_vectors().items():
        value, used = decode_length(bytes.fromhex(hexed))
        assert value == n and used == len(bytes.fromhex(hexed)), n
    assert encode_length(16383).hex() == "bfff"
    assert encode_length(16384).hex() == "c100"
    assert encode_length(65536).hex() == "c400"
    assert fragment_plan(65535) == [16384, 16384, 16384, 16383]
    print("asn1_per_boundary self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
