#!/usr/bin/env python3
"""RFC 8999 QUIC version-independent packet invariants (#25346).

A demultiplexer / middlebox-safe parser may rely only on the fields
RFC 8999 guarantees across every QUIC version:
  * the Header Form bit (most significant bit of the first byte);
  * for Long Headers: the 32-bit Version, then DCID length + DCID,
    then SCID length + SCID (each length 0-255);
  * Version 0x00000000 marks a Version Negotiation packet;
  * for Short Headers: only that a DCID follows, whose length the
    endpoint knows out of band -- nothing else is version-independent.

This module parses exactly those fields and nothing version-specific,
so arbitrary future version numbers demultiplex the same way.
"""
from __future__ import annotations

import struct
from dataclasses import dataclass

VERSION_NEGOTIATION = 0x00000000
MAX_CID_LENGTH = 255


class InvariantError(ValueError):
    pass


@dataclass(frozen=True)
class LongHeader:
    version: int
    dcid: bytes
    scid: bytes
    rest: bytes

    @property
    def is_version_negotiation(self) -> bool:
        return self.version == VERSION_NEGOTIATION


@dataclass(frozen=True)
class ShortHeader:
    dcid: bytes
    rest: bytes


def header_form(packet: bytes) -> str:
    if not packet:
        raise InvariantError("empty packet has no Header Form bit")
    return "long" if packet[0] & 0x80 else "short"


def parse_long_header(packet: bytes) -> LongHeader:
    if header_form(packet) != "long":
        raise InvariantError("Header Form bit clear: not a Long Header")
    if len(packet) < 1 + 4 + 1:
        raise InvariantError("truncated Long Header before DCID length")
    (version,) = struct.unpack(">I", packet[1:5])
    offset = 5
    dcid_len = packet[offset]
    offset += 1
    if len(packet) < offset + dcid_len + 1:
        raise InvariantError("truncated Long Header in DCID/SCID length")
    dcid = packet[offset:offset + dcid_len]
    offset += dcid_len
    scid_len = packet[offset]
    offset += 1
    if len(packet) < offset + scid_len:
        raise InvariantError("truncated Long Header in SCID")
    scid = packet[offset:offset + scid_len]
    offset += scid_len
    return LongHeader(version, dcid, scid, packet[offset:])


def parse_short_header(packet: bytes, dcid_length: int) -> ShortHeader:
    """Short Headers carry no DCID length on the wire (RFC 8999 5.2):
    the receiver must know it from the connection, so it is a
    required parameter rather than something guessed from the packet."""
    if header_form(packet) != "short":
        raise InvariantError("Header Form bit set: not a Short Header")
    if not 0 <= dcid_length <= MAX_CID_LENGTH:
        raise InvariantError(f"DCID length {dcid_length} outside 0-255")
    if len(packet) < 1 + dcid_length:
        raise InvariantError("truncated Short Header in DCID")
    return ShortHeader(packet[1:1 + dcid_length],
                       packet[1 + dcid_length:])


def build_long_header(version: int, dcid: bytes, scid: bytes,
                      rest: bytes = b"", first_byte_low: int = 0) -> bytes:
    if not 0 <= version <= 0xFFFFFFFF:
        raise InvariantError("version does not fit 32 bits")
    for name, cid in (("DCID", dcid), ("SCID", scid)):
        if len(cid) > MAX_CID_LENGTH:
            raise InvariantError(f"{name} longer than 255 bytes")
    first = 0x80 | (first_byte_low & 0x7F)
    return (bytes([first]) + struct.pack(">I", version)
            + bytes([len(dcid)]) + dcid
            + bytes([len(scid)]) + scid + rest)


def demux_key(packet: bytes, short_dcid_length: int | None = None) -> bytes:
    """The only routing key a version-independent demux may use: DCID."""
    if header_form(packet) == "long":
        return parse_long_header(packet).dcid
    if short_dcid_length is None:
        raise InvariantError(
            "Short Header demux needs the connection's DCID length")
    return parse_short_header(packet, short_dcid_length).dcid


def supported_versions(packet: bytes) -> list[int]:
    """Versions listed in a Version Negotiation packet (rest of the
    packet is a sequence of 32-bit version numbers)."""
    header = parse_long_header(packet)
    if not header.is_version_negotiation:
        raise InvariantError("not a Version Negotiation packet")
    if len(header.rest) % 4:
        raise InvariantError("Version Negotiation body not multiple of 4")
    return [struct.unpack(">I", header.rest[i:i + 4])[0]
            for i in range(0, len(header.rest), 4)]


def self_check() -> None:
    # Arbitrary future versions parse identically to v1/v2.
    for version in (0x00000001, 0x6B3343CF, 0xDEADBEEF, 0x00000000):
        packet = build_long_header(version, b"\x01\x02", b"\x03", b"payload")
        header = parse_long_header(packet)
        assert header.version == version
        assert header.dcid == b"\x01\x02" and header.scid == b"\x03"
        assert header.rest == b"payload"
        assert demux_key(packet) == b"\x01\x02"
    # Zero-length and maximal CIDs.
    for cid_len in (0, 1, 20, 255):
        packet = build_long_header(1, bytes(cid_len), b"")
        assert len(parse_long_header(packet).dcid) == cid_len
    # Version Negotiation listing.
    vn = build_long_header(0, b"a", b"b",
                           struct.pack(">II", 1, 0x6B3343CF))
    assert supported_versions(vn) == [1, 0x6B3343CF]
    # Short header needs the known DCID length.
    assert parse_short_header(b"\x40\xaa\xbbcc", 2).dcid == b"\xaa\xbb"
    print("quic_invariant self-check ok")


if __name__ == "__main__":
    self_check()
