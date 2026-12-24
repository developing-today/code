#!/usr/bin/env python3
"""RFC 9250 DNS-over-QUIC guardrails (#25330).

Checks the three rules a DoQ client/proxy must not get wrong:
  * the DNS Message ID on a DoQ stream is always zero (the QUIC stream
    itself correlates request/response, RFC 9250 section 4.2);
  * 0-RTT early data carries only replay-safe opcodes (QUERY/NOTIFY --
    never UPDATE or other state-changing opcodes);
  * when UDP/853 is blocked, per-server fallback backoff grows
    exponentially to a cap instead of hammering or giving up at once.
"""

from __future__ import annotations

import struct
from dataclasses import dataclass, field

DOQ_PORT = 853
DOQ_ALPN = "doq"
OPCODE_QUERY = 0
OPCODE_IQUERY = 1
OPCODE_STATUS = 2
OPCODE_NOTIFY = 4
OPCODE_UPDATE = 5
EARLY_DATA_OPCODES = frozenset({OPCODE_QUERY, OPCODE_NOTIFY})


class DoQError(ValueError):
    pass


def dns_header(message: bytes) -> tuple[int, int]:
    """Return (message_id, opcode) from a DNS message header."""
    if len(message) < 12:
        raise DoQError("DNS message shorter than the 12-byte header")
    message_id, flags = struct.unpack(">HH", message[:4])
    return message_id, (flags >> 11) & 0x0F


def check_outbound_message(message: bytes) -> None:
    """An outbound DoQ message must carry Message ID zero."""
    message_id, _ = dns_header(message)
    if message_id != 0:
        raise DoQError(f"DoQ Message ID must be 0, got {message_id} (RFC 9250 4.2)")


def check_stream_payload(payload: bytes) -> bytes:
    """Validate one DoQ stream payload: 2-byte length prefix + message.

    Returns the DNS message.  The length prefix must cover exactly the
    message (no truncation, no trailing bytes on the stream)."""
    if len(payload) < 2:
        raise DoQError("DoQ stream payload missing 2-byte length prefix")
    (declared,) = struct.unpack(">H", payload[:2])
    message = payload[2:]
    if declared != len(message):
        raise DoQError(f"length prefix {declared} != message length {len(message)}")
    check_outbound_message(message)
    return message


def early_data_allowed(message: bytes) -> bool:
    """0-RTT may only carry replay-safe opcodes (QUERY/NOTIFY)."""
    _, opcode = dns_header(message)
    return opcode in EARLY_DATA_OPCODES


def check_early_data(message: bytes) -> None:
    check_outbound_message(message)
    if not early_data_allowed(message):
        _, opcode = dns_header(message)
        raise DoQError(
            f"opcode {opcode} must not be sent in 0-RTT early data; "
            "only QUERY/NOTIFY are replay-safe"
        )


@dataclass
class FallbackBackoff:
    """Per-server exponential backoff when UDP/853 is blocked.

    Delay doubles per consecutive failure from ``base`` seconds, capped
    at ``cap``; a success resets the ladder.  Time is injected so the
    policy is testable without sleeping."""

    base: float = 1.0
    cap: float = 300.0
    _failures: dict[str, int] = field(default_factory=dict)
    _next_allowed: dict[str, float] = field(default_factory=dict)

    def delay_for(self, failures: int) -> float:
        if failures <= 0:
            return 0.0
        return min(self.cap, self.base * (2 ** (failures - 1)))

    def record_failure(self, server: str, now: float) -> float:
        failures = self._failures.get(server, 0) + 1
        self._failures[server] = failures
        delay = self.delay_for(failures)
        self._next_allowed[server] = now + delay
        return delay

    def record_success(self, server: str) -> None:
        self._failures.pop(server, None)
        self._next_allowed.pop(server, None)

    def allowed(self, server: str, now: float) -> bool:
        return now >= self._next_allowed.get(server, 0.0)

    def failures(self, server: str) -> int:
        return self._failures.get(server, 0)


def audit_config(config: dict) -> list[str]:
    """Audit a DoQ client/proxy config mapping; returns findings."""
    findings: list[str] = []
    if config.get("port", DOQ_PORT) != DOQ_PORT:
        findings.append(f"port must be {DOQ_PORT} for DoQ")
    alpn = config.get("alpn", [DOQ_ALPN])
    if DOQ_ALPN not in alpn:
        findings.append("ALPN must offer 'doq'")
    if config.get("message_id", "zero") != "zero":
        findings.append("message_id mode must be 'zero' on DoQ streams")
    early = config.get("early_data_opcodes", [])
    bad = [op for op in early if op not in EARLY_DATA_OPCODES]
    if bad:
        findings.append(
            f"early_data_opcodes {bad} are not replay-safe; "
            "only QUERY(0)/NOTIFY(4) may use 0-RTT"
        )
    if config.get("fallback") is None:
        findings.append(
            "no fallback configured for blocked UDP/853; "
            "per-server backoff to another transport is required"
        )
    return findings


def _message(message_id: int, opcode: int) -> bytes:
    return struct.pack(">HHHHHH", message_id, opcode << 11, 1, 0, 0, 0)


def self_check() -> None:
    check_outbound_message(_message(0, OPCODE_QUERY))
    payload = struct.pack(">H", 12) + _message(0, OPCODE_QUERY)
    assert check_stream_payload(payload) == _message(0, OPCODE_QUERY)
    assert early_data_allowed(_message(0, OPCODE_QUERY))
    assert not early_data_allowed(_message(0, OPCODE_UPDATE))
    backoff = FallbackBackoff()
    assert backoff.record_failure("dns.example", 0.0) == 1.0
    assert backoff.record_failure("dns.example", 1.0) == 2.0
    assert not backoff.allowed("dns.example", 2.0)
    assert backoff.allowed("dns.example", 3.0)
    assert audit_config({"fallback": "dot"}) == []
    print("doq_guardrails self-check ok")


if __name__ == "__main__":
    self_check()
