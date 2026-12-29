#!/usr/bin/env python3
"""EDNS(0) Block-Length Padding policy checks (RFC 7830 / RFC 8467, #27288).

Encrypted DNS transports (DoT, DoH, DoQ) pad messages to a block-size
multiple with the EDNS(0) Padding option (option code 12): 128-byte blocks
for queries and 468-byte blocks for responses (RFC 8467 section 4.1).
Cleartext UDP/TCP must omit padding, and TLS compression must be disabled on
the encrypted transports so padding is not defeated by compression length
leakage.
"""

from __future__ import annotations

import struct
import sys

PADDING_OPTION_CODE = 12
QUERY_BLOCK = 128
RESPONSE_BLOCK = 468
ENCRYPTED_TRANSPORTS = frozenset({"dot", "doh", "doq"})
CLEARTEXT_TRANSPORTS = frozenset({"udp", "tcp"})


def block_size(direction: str) -> int:
    if direction == "query":
        return QUERY_BLOCK
    if direction == "response":
        return RESPONSE_BLOCK
    raise ValueError(f"unknown direction: {direction!r}")


def padded_length(message_length: int, transport: str, direction: str) -> int:
    """Total length after padding; cleartext transports are never padded."""
    if message_length < 0:
        raise ValueError("message_length must be non-negative")
    transport = transport.lower()
    if transport in CLEARTEXT_TRANSPORTS:
        return message_length
    if transport not in ENCRYPTED_TRANSPORTS:
        raise ValueError(f"unknown transport: {transport!r}")
    block = block_size(direction)
    if message_length == 0:
        return block
    return ((message_length + block - 1) // block) * block


def padding_octets(message_length: int, transport: str, direction: str) -> int:
    """Padding option data length needed (excluding the 4-byte option header)."""
    total = padded_length(message_length, transport, direction)
    if total == message_length:
        return 0
    # The option header itself (code + length) counts toward the block.
    return max(total - message_length - 4, 0)


def encode_padding_option(octets: int) -> bytes:
    if octets < 0 or octets > 0xFFFF:
        raise ValueError("padding length out of range")
    return struct.pack("!HH", PADDING_OPTION_CODE, octets) + b"\x00" * octets


def decode_padding_option(data: bytes) -> int:
    """Validate an EDNS(0) option and return its padding length."""
    if len(data) < 4:
        raise ValueError("option shorter than its 4-byte header")
    code, length = struct.unpack("!HH", data[:4])
    if code != PADDING_OPTION_CODE:
        raise ValueError(f"option code {code} is not Padding (12)")
    if len(data) != 4 + length:
        raise ValueError("option length does not match buffer")
    if any(data[4:]):
        raise ValueError("padding octets must be zero (RFC 7830)")
    return length


def check_client_config(config: dict) -> list[str]:
    """Return policy findings for one resolver client configuration."""
    findings: list[str] = []
    transport = str(config.get("transport", "")).lower()
    if transport not in ENCRYPTED_TRANSPORTS | CLEARTEXT_TRANSPORTS:
        return [f"unknown transport: {transport!r}"]
    emits = bool(config.get("emits_padding", False))
    if transport in ENCRYPTED_TRANSPORTS:
        if not emits:
            findings.append(f"{transport}: EDNS(0) padding option not emitted")
        if config.get("query_block", QUERY_BLOCK) != QUERY_BLOCK:
            findings.append(f"{transport}: query block must be {QUERY_BLOCK}")
        if config.get("response_block", RESPONSE_BLOCK) != RESPONSE_BLOCK:
            findings.append(f"{transport}: response block must be {RESPONSE_BLOCK}")
        if config.get("tls_compression", False):
            findings.append(f"{transport}: TLS compression must be disabled")
    elif emits:
        findings.append(f"{transport}: padding must be omitted on cleartext")
    return findings


def main(argv: list[str]) -> int:
    for transport in sorted(ENCRYPTED_TRANSPORTS):
        for direction in ("query", "response"):
            print(
                f"{transport} {direction} block={block_size(direction)} "
                f"padded(1)={padded_length(1, transport, direction)}"
            )
    print("cleartext padding omitted:", padded_length(1, "udp", "query") == 1)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
