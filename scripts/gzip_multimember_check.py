#!/usr/bin/env python3
"""Multi-member gzip decoding and ISIZE handling checks (#25882).

RFC 1952 allows a gzip file to be the concatenation of independent
members; a streaming decoder must continue past the first member's
8-byte trailer (CRC32 + ISIZE) instead of stopping.  ISIZE is the
member's uncompressed length modulo 2**32, so it must never be used
to pre-allocate a buffer: a stream over 4 GiB reports a small ISIZE,
and a hostile stream can claim any ISIZE at all.  Buffers grow from
actual output, capped per chunk.

This module decodes member-by-member, verifies each trailer ISIZE
against the real payload length mod 2**32, rejects trailing garbage
and truncation, and exposes the allocation cap a streaming decoder
should apply.
"""

from __future__ import annotations

import gzip
import sys
import zlib

GZIP_MAGIC = b"\x1f\x8b"
MAX_CHUNK = 1024 * 1024
ISIZE_MODULUS = 1 << 32


def initial_buffer_size(isize: int, cap: int = MAX_CHUNK) -> int:
    """First allocation for a member claiming ``isize`` bytes.

    Never trust ISIZE beyond the cap: it wraps mod 2**32 and is
    attacker-controlled in untrusted streams.
    """
    if isize < 0:
        raise ValueError("ISIZE cannot be negative")
    return min(max(isize, 1), cap)


def parse_members(data: bytes) -> list[dict]:
    """Decode every member; return per-member payload/trailer info."""
    if not data:
        raise ValueError("empty input is not a gzip stream")
    members = []
    remaining = data
    offset = 0
    while remaining:
        if not remaining.startswith(GZIP_MAGIC):
            raise ValueError(f"trailing garbage at offset {offset}: not a gzip member")
        decompressor = zlib.decompressobj(wbits=31)
        try:
            payload = decompressor.decompress(remaining)
            payload += decompressor.flush()
        except zlib.error as exc:
            raise ValueError(f"corrupt gzip member at {offset}: {exc}")
        if not decompressor.eof:
            raise ValueError(f"truncated gzip member at offset {offset}")
        consumed = len(remaining) - len(decompressor.unused_data)
        trailer = remaining[consumed - 8 : consumed]
        isize = int.from_bytes(trailer[4:8], "little")
        if isize != len(payload) % ISIZE_MODULUS:
            raise ValueError(
                f"ISIZE mismatch at offset {offset}: trailer says "
                f"{isize}, payload is {len(payload)} "
                f"(mod 2**32 = {len(payload) % ISIZE_MODULUS})"
            )
        members.append(
            {
                "offset": offset,
                "payload": payload,
                "isize": isize,
                "compressed_bytes": consumed,
            }
        )
        offset += consumed
        remaining = decompressor.unused_data
    return members


def decode_multimember(data: bytes) -> bytes:
    """Concatenated payload of all members, in order."""
    return b"".join(m["payload"] for m in parse_members(data))


def main(argv: list[str]) -> int:
    if len(argv) >= 2:
        with open(argv[1], "rb") as handle:
            data = handle.read()
    else:
        data = gzip.compress(b"first-") + gzip.compress(b"second")
    members = parse_members(data)
    total = sum(len(m["payload"]) for m in members)
    print(f"gzip_multimember_check: members={len(members)} payload_bytes={total} ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
