#!/usr/bin/env python3
"""EDNS(0) OPT pseudo-RR hop-by-hop policy (RFC 6891 / STD 75, #27228).

Rules encoded:
- OPT is hop-by-hop: never cache it, never forward a received OPT record
  verbatim to the next hop; each sender builds its own.
- OPT RDATA is a sequence of (OPTION-CODE u16, OPTION-LENGTH u16, data)
  tuples; parsing is order-independent and duplicate codes are preserved
  in wire order for the caller to adjudicate.
- UDP payload advertisements are capped (default 1232, the DNS Flag Day
  2020 value that avoids IP fragmentation on common paths); values below
  the 512-byte classic DNS floor are refused, and truncation (TC=1)
  requires TCP retry rather than a larger UDP advertisement.
"""

from __future__ import annotations

import struct
import sys
from dataclasses import dataclass

OPT_TYPE = 41
CLASSIC_UDP_FLOOR = 512
DEFAULT_UDP_CAP = 1232
MAX_UDP_PAYLOAD = 65535


@dataclass(frozen=True)
class OptOption:
    code: int
    data: bytes


@dataclass(frozen=True)
class OptRecord:
    udp_payload_size: int
    extended_rcode: int
    version: int
    dnssec_ok: bool
    options: tuple[OptOption, ...]


def parse_opt_rdata(rdata: bytes) -> tuple[OptOption, ...]:
    """Parse OPT RDATA option tuples; order-independent for callers."""
    options: list[OptOption] = []
    offset = 0
    while offset < len(rdata):
        if offset + 4 > len(rdata):
            raise ValueError("truncated OPT option header")
        code, length = struct.unpack_from("!HH", rdata, offset)
        offset += 4
        if offset + length > len(rdata):
            raise ValueError(f"truncated OPT option {code} data")
        options.append(OptOption(code, rdata[offset : offset + length]))
        offset += length
    return tuple(options)


def options_by_code(options: tuple[OptOption, ...]) -> dict[int, list[bytes]]:
    """Group option data by code regardless of wire order."""
    grouped: dict[int, list[bytes]] = {}
    for opt in options:
        grouped.setdefault(opt.code, []).append(opt.data)
    return grouped


def build_opt(
    udp_payload_size: int,
    *,
    dnssec_ok: bool = False,
    options: tuple[OptOption, ...] = (),
    cap: int = DEFAULT_UDP_CAP,
) -> OptRecord:
    """Build this hop's own OPT record; the advertised size is capped."""
    if udp_payload_size < CLASSIC_UDP_FLOOR:
        raise ValueError(
            f"UDP payload {udp_payload_size} below classic floor "
            f"{CLASSIC_UDP_FLOOR}; omit OPT instead"
        )
    if cap < CLASSIC_UDP_FLOOR or cap > MAX_UDP_PAYLOAD:
        raise ValueError(f"invalid UDP cap {cap}")
    return OptRecord(
        udp_payload_size=min(udp_payload_size, cap),
        extended_rcode=0,
        version=0,
        dnssec_ok=dnssec_ok,
        options=options,
    )


def forward_opt(received: OptRecord | None) -> None:
    """A received OPT is never forwarded or cached across hops."""
    return None


def cache_opt(received: OptRecord | None) -> None:
    """OPT records must not enter any cache (RFC 6891 section 7)."""
    return None


def next_transport(*, truncated: bool, advertised_udp: int) -> str:
    """TC=1 means retry over TCP; never answer truncation by raising UDP."""
    if truncated:
        return "tcp"
    if advertised_udp < CLASSIC_UDP_FLOOR:
        raise ValueError("advertised UDP payload below classic floor")
    return "udp"


def _self_check() -> None:
    rdata = (
        struct.pack("!HH", 12, 4)
        + b"\x00\x00\x00\x00"
        + struct.pack("!HH", 8, 4)
        + b"\x01\x02\x03\x04"
    )
    opts = parse_opt_rdata(rdata)
    assert options_by_code(opts)[8] == [b"\x01\x02\x03\x04"]
    assert build_opt(4096).udp_payload_size == DEFAULT_UDP_CAP
    assert next_transport(truncated=True, advertised_udp=1232) == "tcp"
    print("edns_opt_policy self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
