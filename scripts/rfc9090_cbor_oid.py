"""RFC 9090 CBOR tags for object identifiers: conformance helper.

Covers developing-today/code#27063:

- Tag 111 (OID) and tag 110 (relative OID), each wrapping a definite-
  length byte string holding the BER content octets: a sequence of
  base-128 subidentifiers (SDNVs).
- Minimal SDNV validation: a subidentifier MUST NOT carry a leading
  0x80 octet (a zero 7-bit group), MUST terminate, and the content
  MUST NOT be empty for a full OID.
- Minimal CBOR head encoding ("tag factoring"): the tag number and
  the byte-string length use the shortest head form; indefinite-length
  byte strings are refused.
- First-subidentifier factoring: value = 40*arc0 + arc1 with arc0 in
  0..2 and arc1 < 40 when arc0 < 2, decoded as arc0 = min(v//40, 2).

Subidentifiers are capped below 2**64 so a hostile content string
cannot force unbounded integers; that bound is documented here rather
than implied by the RFC.

Stdlib only.
"""

from __future__ import annotations

TAG_RELATIVE_OID = 110
TAG_OID = 111
_MAX_SUBIDENTIFIER = (1 << 64) - 1


class OidError(ValueError):
    """Raised on any non-conforming OID / CBOR-tag encoding."""


def encode_sdnv(value: int) -> bytes:
    if value < 0 or value > _MAX_SUBIDENTIFIER:
        raise OidError(f"subidentifier out of supported range: {value}")
    groups = [value & 0x7F]
    value >>= 7
    while value:
        groups.append(value & 0x7F)
        value >>= 7
    groups.reverse()
    return bytes(
        [g | 0x80 for g in groups[:-1]] + [groups[-1]]
    )


def decode_sdnvs(content: bytes) -> list[int]:
    """Decode a whole content string into subidentifiers, strictly."""
    values: list[int] = []
    i = 0
    while i < len(content):
        if content[i] == 0x80:
            raise OidError("non-minimal SDNV: leading zero group (0x80)")
        value = 0
        while True:
            if i >= len(content):
                raise OidError("truncated SDNV: continuation past end")
            octet = content[i]
            i += 1
            value = (value << 7) | (octet & 0x7F)
            if value > _MAX_SUBIDENTIFIER:
                raise OidError("subidentifier exceeds 2**64 - 1 bound")
            if not octet & 0x80:
                break
        values.append(value)
    return values


def oid_to_content(arcs: list[int]) -> bytes:
    if len(arcs) < 2:
        raise OidError("an OID needs at least two arcs")
    arc0, arc1 = arcs[0], arcs[1]
    if not 0 <= arc0 <= 2:
        raise OidError(f"first arc must be 0, 1 or 2, got {arc0}")
    if arc0 < 2 and not 0 <= arc1 < 40:
        raise OidError("second arc must be < 40 when first arc is < 2")
    if any(arc < 0 for arc in arcs):
        raise OidError("arcs must be non-negative")
    first = 40 * arc0 + arc1
    return b"".join(encode_sdnv(v) for v in [first, *arcs[2:]])


def content_to_oid(content: bytes) -> list[int]:
    if not content:
        raise OidError("OID content must not be empty")
    values = decode_sdnvs(content)
    first = values[0]
    arc0 = min(first // 40, 2)
    arc1 = first - 40 * arc0
    return [arc0, arc1, *values[1:]]


def relative_oid_to_content(arcs: list[int]) -> bytes:
    if not arcs:
        raise OidError("a relative OID needs at least one arc")
    if any(arc < 0 for arc in arcs):
        raise OidError("arcs must be non-negative")
    return b"".join(encode_sdnv(v) for v in arcs)


def content_to_relative_oid(content: bytes) -> list[int]:
    if not content:
        raise OidError("relative OID content must not be empty")
    return decode_sdnvs(content)


def _encode_head(major: int, value: int) -> bytes:
    """Shortest-form CBOR head for major type + argument."""
    prefix = major << 5
    if value < 24:
        return bytes([prefix | value])
    if value < 256:
        return bytes([prefix | 24, value])
    if value < 65536:
        return bytes([prefix | 25]) + value.to_bytes(2, "big")
    if value < 1 << 32:
        return bytes([prefix | 26]) + value.to_bytes(4, "big")
    return bytes([prefix | 27]) + value.to_bytes(8, "big")


def encode_tagged_oid(arcs: list[int]) -> bytes:
    content = oid_to_content(arcs)
    return _encode_head(6, TAG_OID) + _encode_head(2, len(content)) + content


def encode_tagged_relative_oid(arcs: list[int]) -> bytes:
    content = relative_oid_to_content(arcs)
    return (
        _encode_head(6, TAG_RELATIVE_OID)
        + _encode_head(2, len(content))
        + content
    )


def _decode_head(data: bytes, offset: int) -> tuple[int, int, int]:
    """Return (major, argument, next_offset), rejecting non-minimal."""
    if offset >= len(data):
        raise OidError("truncated CBOR head")
    initial = data[offset]
    major, info = initial >> 5, initial & 0x1F
    if info < 24:
        return major, info, offset + 1
    widths = {24: 1, 25: 2, 26: 4, 27: 8}
    if info == 31:
        raise OidError("indefinite-length encoding refused")
    if info not in widths:
        raise OidError(f"reserved additional information {info}")
    width = widths[info]
    end = offset + 1 + width
    if end > len(data):
        raise OidError("truncated CBOR head argument")
    value = int.from_bytes(data[offset + 1 : end], "big")
    if len(_encode_head(major, value)) != 1 + width:
        raise OidError("non-minimal CBOR head encoding")
    return major, value, end


def decode_tagged(data: bytes) -> tuple[str, list[int]]:
    """Decode a tagged OID; returns ("oid"|"relative-oid", arcs)."""
    major, tag, offset = _decode_head(data, 0)
    if major != 6:
        raise OidError("expected a CBOR tag (major type 6)")
    if tag not in (TAG_OID, TAG_RELATIVE_OID):
        raise OidError(f"unsupported tag {tag}, expected 110 or 111")
    major, length, offset = _decode_head(data, offset)
    if major != 2:
        raise OidError("tagged OID content must be a byte string")
    content = data[offset : offset + length]
    if len(content) != length:
        raise OidError("truncated byte-string content")
    if offset + length != len(data):
        raise OidError("trailing bytes after tagged OID")
    if tag == TAG_OID:
        return "oid", content_to_oid(content)
    return "relative-oid", content_to_relative_oid(content)
