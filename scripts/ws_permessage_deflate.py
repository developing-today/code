#!/usr/bin/env python3
"""WebSocket permessage-deflate memory cap & RSV1 audit (#25397).

RFC 7692 rules a gateway must enforce:
  * RSV1 marks a compressed *data* message and may appear only on the
    first fragment (text/binary opcode) when the extension was
    negotiated; control frames and continuation frames must have
    RSV1 = 0.  RSV2/RSV3 are always 0 without another extension.
  * Context takeover keeps a 2**window_bits LZ77 window per
    connection per direction; on high-fanout endpoints that is a
    memory-amplification knob, so require no_context_takeover or a
    bounded window (9-12 bits) and cap the decompressed message size
    against zip-bomb expansion.
"""
from __future__ import annotations

OP_CONTINUATION = 0
OP_TEXT = 1
OP_BINARY = 2
OP_CLOSE = 8
OP_PING = 9
OP_PONG = 10
CONTROL_OPCODES = frozenset({OP_CLOSE, OP_PING, OP_PONG})
DATA_OPCODES = frozenset({OP_TEXT, OP_BINARY})

MIN_WINDOW_BITS = 8   # RFC 7692: 8 is negotiated but means 9 in zlib
MAX_WINDOW_BITS = 15
BOUNDED_WINDOW_BITS = 12
DEFAULT_MAX_DECOMPRESSED = 16 * 1024 * 1024
DEFAULT_MAX_RATIO = 100


class DeflateError(ValueError):
    pass


def validate_frame(first_byte: int, *, negotiated: bool) -> None:
    """Validate FIN/RSV/opcode byte against RFC 7692 RSV1 rules."""
    rsv1 = bool(first_byte & 0x40)
    rsv2 = bool(first_byte & 0x20)
    rsv3 = bool(first_byte & 0x10)
    opcode = first_byte & 0x0F
    if rsv2 or rsv3:
        raise DeflateError("RSV2/RSV3 set without a negotiated extension")
    if not rsv1:
        return
    if not negotiated:
        raise DeflateError("RSV1 set but permessage-deflate not negotiated")
    if opcode in CONTROL_OPCODES:
        raise DeflateError("RSV1 must be 0 on control frames")
    if opcode == OP_CONTINUATION:
        raise DeflateError(
            "RSV1 belongs on the first fragment, not a continuation")
    if opcode not in DATA_OPCODES:
        raise DeflateError(f"RSV1 set on reserved opcode {opcode}")


def parse_params(params: str) -> dict[str, str | None]:
    """Parse permessage-deflate extension parameters."""
    parsed: dict[str, str | None] = {}
    for part in params.split(";"):
        part = part.strip()
        if not part or part == "permessage-deflate":
            continue
        if "=" in part:
            name, _, value = part.partition("=")
            parsed[name.strip()] = value.strip().strip('"')
        else:
            parsed[part] = None
    return parsed


def window_bits(params: dict, side: str) -> int | None:
    raw = params.get(f"{side}_max_window_bits")
    if raw is None:
        return None
    try:
        bits = int(raw)
    except (TypeError, ValueError):
        raise DeflateError(f"{side}_max_window_bits not an integer: {raw!r}")
    if not MIN_WINDOW_BITS <= bits <= MAX_WINDOW_BITS:
        raise DeflateError(
            f"{side}_max_window_bits {bits} outside "
            f"{MIN_WINDOW_BITS}-{MAX_WINDOW_BITS}")
    return bits


def effective_window_bytes(bits: int | None, no_context_takeover: bool) -> int:
    """Retained LZ77 window per connection/direction.  Without
    context takeover the window is discarded between messages, so the
    retained cost is zero; bits=8 behaves as 9 (zlib limitation)."""
    if no_context_takeover:
        return 0
    return 1 << max(bits or MAX_WINDOW_BITS, 9)


def audit_endpoint(config: dict) -> list[str]:
    """Audit one gateway endpoint config; returns findings."""
    findings: list[str] = []
    params = parse_params(config.get("permessage_deflate", ""))
    high_fanout = bool(config.get("high_fanout"))
    connections = int(config.get("max_connections", 0))
    cap = int(config.get("memory_cap_bytes", 0))
    retained = 0
    for side in ("server", "client"):
        no_takeover = f"{side}_no_context_takeover" in params
        try:
            bits = window_bits(params, side)
        except DeflateError as exc:
            findings.append(str(exc))
            continue
        if high_fanout and not no_takeover and (
                bits is None or bits > BOUNDED_WINDOW_BITS):
            findings.append(
                f"high-fanout endpoint: {side} context takeover with "
                f"window_bits={bits or MAX_WINDOW_BITS}; require "
                f"{side}_no_context_takeover or window bits "
                f"9-{BOUNDED_WINDOW_BITS}")
        retained += effective_window_bytes(bits, no_takeover)
    if connections and cap and retained * connections > cap:
        findings.append(
            f"retained deflate windows {retained} B/conn x "
            f"{connections} conns exceeds memory cap {cap} B")
    if not config.get("max_decompressed_bytes"):
        findings.append(
            "no max_decompressed_bytes cap; compressed messages can "
            "expand unbounded (zip bomb)")
    return findings


def check_decompressed(compressed_len: int, decompressed_len: int, *,
                       max_bytes: int = DEFAULT_MAX_DECOMPRESSED,
                       max_ratio: int = DEFAULT_MAX_RATIO) -> None:
    if decompressed_len > max_bytes:
        raise DeflateError(
            f"decompressed message {decompressed_len} B exceeds "
            f"cap {max_bytes} B")
    if compressed_len > 0 and decompressed_len > compressed_len * max_ratio:
        raise DeflateError(
            f"expansion ratio {decompressed_len / compressed_len:.0f}x "
            f"exceeds {max_ratio}x")


def self_check() -> None:
    validate_frame(0xC1, negotiated=True)    # FIN+RSV1+text
    validate_frame(0x81, negotiated=False)   # plain text
    for bad, negotiated in ((0xC9, True), (0xC0, True), (0xC1, False),
                            (0xA1, True)):
        try:
            validate_frame(bad, negotiated=negotiated)
        except DeflateError:
            pass
        else:
            raise AssertionError(f"frame {bad:#x} should be rejected")
    good = {"permessage_deflate":
            "permessage-deflate; server_no_context_takeover; "
            "client_no_context_takeover",
            "high_fanout": True, "max_connections": 10000,
            "memory_cap_bytes": 1 << 30,
            "max_decompressed_bytes": DEFAULT_MAX_DECOMPRESSED}
    assert audit_endpoint(good) == []
    bad_cfg = dict(good, permessage_deflate="permessage-deflate")
    assert len(audit_endpoint(bad_cfg)) == 2
    check_decompressed(1000, 50000)
    print("ws_permessage_deflate self-check ok")


if __name__ == "__main__":
    self_check()
