#!/usr/bin/env python3
"""TLS padding extension (21) validation, RFC 7685 (#25651).

Clients pad a ClientHello whose length falls in [256, 512) up to
512 bytes with a padding(21) extension so middleboxes that mishandle
that size range never see it; ECH clients use the same extension for
length hiding.  The payload must be all zero bytes -- non-zero
padding is a covert channel -- the 4-byte extension header (2-byte
type + 2-byte length) counts toward the total, and a server must
never echo padding(21) in ServerHello.
"""
from __future__ import annotations

PADDING_TYPE = 21
HEADER_LEN = 4
PAD_FLOOR = 256
PAD_TARGET = 512


class PaddingError(ValueError):
    pass


def build_padding(payload_len: int) -> bytes:
    """A padding(21) extension: header + zero-filled payload."""
    if isinstance(payload_len, bool) or not isinstance(payload_len, int):
        raise PaddingError(f"payload length {payload_len!r} not an int")
    if payload_len < 0 or payload_len > 0xFFFF:
        raise PaddingError(
            f"payload length {payload_len} outside uint16 range")
    return (PADDING_TYPE.to_bytes(2, "big")
            + payload_len.to_bytes(2, "big")
            + b"\x00" * payload_len)


def needed_payload_len(hello_len: int) -> int | None:
    """Payload bytes to reach PAD_TARGET, or None when RFC 7685
    padding does not apply (hello outside [256, 512)).  The 4-byte
    header is part of the accounting: a 508-byte hello needs a
    zero-length payload, and 509..511 cannot land exactly on 512,
    so the minimal zero-length extension is used."""
    if isinstance(hello_len, bool) or not isinstance(hello_len, int) \
            or hello_len < 0:
        raise PaddingError(f"hello length {hello_len!r} invalid")
    if not (PAD_FLOOR <= hello_len < PAD_TARGET):
        return None
    return max(0, PAD_TARGET - hello_len - HEADER_LEN)


def parse_extensions(data: bytes) -> list[tuple[int, bytes]]:
    """Parse a TLS extension block strictly: every header and body
    must fit exactly, with no trailing bytes."""
    extensions = []
    offset = 0
    while offset < len(data):
        if offset + HEADER_LEN > len(data):
            raise PaddingError(
                f"truncated extension header at offset {offset}")
        ext_type = int.from_bytes(data[offset:offset + 2], "big")
        ext_len = int.from_bytes(data[offset + 2:offset + 4], "big")
        offset += HEADER_LEN
        if offset + ext_len > len(data):
            raise PaddingError(
                f"extension {ext_type} declares {ext_len} bytes but "
                f"only {len(data) - offset} remain")
        extensions.append((ext_type, data[offset:offset + ext_len]))
        offset += ext_len
    return extensions


def validate_client_extensions(data: bytes, *, hello_len=None) -> bool:
    """ClientHello rules: at most one padding(21), payload all zero,
    and when hello_len (length before padding) is given the total
    must satisfy the RFC 7685 size accounting."""
    extensions = parse_extensions(data)
    paddings = [body for ext_type, body in extensions
                if ext_type == PADDING_TYPE]
    if len(paddings) > 1:
        raise PaddingError("duplicate padding(21) extensions")
    if paddings and any(paddings[0]):
        raise PaddingError(
            "non-zero padding(21) payload; padding bytes are a "
            "covert channel and must be zero-filled")
    if hello_len is not None:
        needed = needed_payload_len(hello_len)
        if needed is not None:
            if not paddings:
                raise PaddingError(
                    f"ClientHello of {hello_len} bytes in "
                    f"[{PAD_FLOOR}, {PAD_TARGET}) carries no "
                    "padding(21) extension")
            if len(paddings[0]) < needed:
                raise PaddingError(
                    f"padding payload {len(paddings[0])} bytes does "
                    f"not reach {PAD_TARGET} with the 4-byte header "
                    f"counted (need >= {needed})")
    return True


def validate_server_extensions(data: bytes) -> bool:
    """Servers must never echo padding(21) in ServerHello."""
    for ext_type, _body in parse_extensions(data):
        if ext_type == PADDING_TYPE:
            raise PaddingError(
                "server echoed padding(21) in ServerHello; RFC 7685 "
                "padding is client-only")
    return True


def validate_ech_padding(data: bytes, *, outer_len: int,
                         target_len: int) -> bool:
    """ECH length hiding: padding must be zero-filled and bring the
    outer ClientHello to at least the target length, header counted."""
    validate_client_extensions(data)
    paddings = [body for ext_type, body in parse_extensions(data)
                if ext_type == PADDING_TYPE]
    total = outer_len + sum(HEADER_LEN + len(body) for body in paddings)
    if total < target_len:
        raise PaddingError(
            f"ECH outer hello reaches {total} bytes, below the "
            f"{target_len}-byte length-hiding target")
    return True


def _self_check() -> None:
    ext = build_padding(10)
    assert len(ext) == HEADER_LEN + 10
    assert ext[:2] == b"\x00\x15" and not any(ext[HEADER_LEN:])
    assert needed_payload_len(300) == PAD_TARGET - 300 - HEADER_LEN
    assert needed_payload_len(508) == 0
    assert needed_payload_len(255) is None
    assert needed_payload_len(512) is None
    assert validate_client_extensions(build_padding(208),
                                      hello_len=300)
    try:
        validate_client_extensions(b"\x00\x15\x00\x02\x01\x02")
    except PaddingError:
        pass
    else:
        raise AssertionError("non-zero padding accepted")
    try:
        validate_server_extensions(build_padding(0))
    except PaddingError:
        pass
    else:
        raise AssertionError("server padding echo accepted")
    print("tls_padding21 self-check ok")


if __name__ == "__main__":
    _self_check()
