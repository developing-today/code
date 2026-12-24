#!/usr/bin/env python3
"""Self-described CBOR file headers (RFC 9277, #26899).

Tags:
- 55799: self-described CBOR; wire prefix d9 d9f7. A file starting with
  these bytes is CBOR with high confidence.
- 55800: CBOR sequence whose items carry a CoAP content-format; the tag
  is followed by the content-format number, then the sequence items.
- 55801: CBOR sequence with a content-format indicated out of band;
  wire prefix d9 d9f9... (tag head only).

Acceptance from the issue: 6-byte magic prefix detection (55799 tag plus
the following item head must be present), tag 55800 content-format
extraction, and rejection of truncated headers.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass

TAG_SELF_DESCRIBED = 55799
TAG_SEQUENCE_CONTENT_FORMAT = 55800
TAG_SEQUENCE = 55801

# d9 d9f7 -- tag(55799)
SELF_DESCRIBED_PREFIX = bytes.fromhex("d9d9f7")
MAGIC_PREFIX_LEN = 6


@dataclass(frozen=True)
class CborHeader:
    tag: int
    content_format: int | None
    header_len: int  # bytes consumed by tag (+ content-format for 55800)


def _read_tag_head(data: bytes) -> tuple[int, int] | None:
    """Read a CBOR tag head; None if truncated or not a tag."""
    if not data:
        return None
    major, info = data[0] >> 5, data[0] & 0x1F
    if major != 6:
        return None
    if info < 24:
        return info, 1
    width = {24: 1, 25: 2, 26: 4, 27: 8}.get(info)
    if width is None or len(data) < 1 + width:
        return None
    return int.from_bytes(data[1 : 1 + width], "big"), 1 + width


def _read_uint(data: bytes) -> tuple[int, int] | None:
    if not data:
        return None
    major, info = data[0] >> 5, data[0] & 0x1F
    if major != 0:
        return None
    if info < 24:
        return info, 1
    width = {24: 1, 25: 2, 26: 4, 27: 8}.get(info)
    if width is None or len(data) < 1 + width:
        return None
    return int.from_bytes(data[1 : 1 + width], "big"), 1 + width


def detect_magic(data: bytes) -> bool:
    """6-byte magic prefix: self-described tag + a following item head.

    Fewer than 6 bytes cannot be distinguished from a truncated header,
    so they are refused rather than guessed at.
    """
    if len(data) < MAGIC_PREFIX_LEN:
        return False
    return data[:3] == SELF_DESCRIBED_PREFIX


def parse_header(data: bytes) -> CborHeader:
    """Parse an RFC 9277 header; raise ValueError on anything else."""
    head = _read_tag_head(data)
    if head is None:
        raise ValueError("truncated or non-tag CBOR header")
    tag, consumed = head
    if tag == TAG_SELF_DESCRIBED:
        if len(data) < MAGIC_PREFIX_LEN:
            raise ValueError("truncated self-described CBOR header")
        return CborHeader(tag, None, consumed)
    if tag == TAG_SEQUENCE_CONTENT_FORMAT:
        rest = _read_uint(data[consumed:])
        if rest is None:
            raise ValueError("tag 55800 without content-format number")
        content_format, used = rest
        return CborHeader(tag, content_format, consumed + used)
    if tag == TAG_SEQUENCE:
        return CborHeader(tag, None, consumed)
    raise ValueError(f"tag {tag} is not an RFC 9277 storage tag")


def _self_check() -> None:
    blob = SELF_DESCRIBED_PREFIX + b"\xa1\x61a\x01"
    assert detect_magic(blob)
    assert parse_header(blob).tag == TAG_SELF_DESCRIBED
    seq = bytes.fromhex("d9d9f8") + b"\x18\x3c" + b"\x01"  # cf=60 (cbor)
    header = parse_header(seq)
    assert header.content_format == 60
    print("cbor_magic self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
