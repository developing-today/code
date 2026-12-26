#!/usr/bin/env python3
"""QUIC TLS 1.3 encryption-level conformance checks (RFC 9001, #24672).

Three wire rules that are easy to get subtly wrong:

- CRYPTO bytes left over at an encryption level when keys upgrade to the
  next level are a PROTOCOL_VIOLATION (0x0a): the peer sent handshake data
  in a packet type that can no longer carry it (RFC 9001 §4.1.4 / RFC 9000
  §19.6). Silently discarding them masks a broken or hostile peer.
- A client Initial datagram is padded to at least 1200 bytes so the path
  can carry the server's response and amplification limits hold
  (RFC 9000 §14.1).
- CONNECTION_CLOSE carrying a TLS alert encodes it as 0x0100 + alert
  description (RFC 9001 §4.8); codes outside 0x0100-0x01ff are not alerts
  and must not be decoded as one.
"""

from __future__ import annotations

LEVELS = ("initial", "early_data", "handshake", "application")
PROTOCOL_VIOLATION = 0x0A
MIN_CLIENT_INITIAL_DATAGRAM = 1200
ALERT_BASE = 0x0100
ALERT_MAX = 0x01FF


def check_level_transition(
    from_level: str, to_level: str, leftover_crypto_bytes: int
) -> list[str]:
    """Leftover CRYPTO at the old level after upgrade = PROTOCOL_VIOLATION."""
    out = []
    for level in (from_level, to_level):
        if level not in LEVELS:
            out.append(f"unknown encryption level {level!r}")
    if out:
        return out
    if LEVELS.index(to_level) <= LEVELS.index(from_level):
        out.append(f"encryption level must advance, not {from_level} -> {to_level}")
    if leftover_crypto_bytes < 0:
        out.append("leftover CRYPTO byte count cannot be negative")
    elif leftover_crypto_bytes > 0:
        out.append(
            f"{leftover_crypto_bytes} CRYPTO bytes left at {from_level} level "
            f"after upgrade to {to_level}: close with PROTOCOL_VIOLATION "
            f"(0x{PROTOCOL_VIOLATION:02x}), do not discard"
        )
    return out


def check_client_initial(
    datagram_len: int, *, is_client: bool = True, contains_initial: bool = True
) -> list[str]:
    """Client Initial datagrams are padded to >= 1200 bytes."""
    if not (is_client and contains_initial):
        return []
    if datagram_len < MIN_CLIENT_INITIAL_DATAGRAM:
        return [
            f"client Initial datagram {datagram_len} bytes < "
            f"{MIN_CLIENT_INITIAL_DATAGRAM}: pad before sending"
        ]
    return []


def encode_tls_alert(alert_description: int) -> int:
    """CONNECTION_CLOSE code for a TLS alert description (0-255)."""
    if not 0 <= alert_description <= 255:
        raise ValueError(f"TLS alert description out of range: {alert_description}")
    return ALERT_BASE + alert_description


def decode_connection_close(code: int) -> dict:
    """Classify a CONNECTION_CLOSE error code."""
    if ALERT_BASE <= code <= ALERT_MAX:
        return {"kind": "tls_alert", "alert_description": code - ALERT_BASE}
    if code == PROTOCOL_VIOLATION:
        return {"kind": "transport", "name": "PROTOCOL_VIOLATION"}
    if 0x00 <= code <= 0xFF:
        return {"kind": "transport", "code": code}
    return {"kind": "unknown", "code": code}


def check_connection_close(code: int, *, claimed_alert: int | None = None) -> list[str]:
    """A claimed TLS alert must match the 0x0100-0x01ff encoding exactly."""
    out = []
    if claimed_alert is not None:
        expected = encode_tls_alert(claimed_alert)
        if code != expected:
            out.append(
                f"CONNECTION_CLOSE 0x{code:04x} does not encode TLS alert "
                f"{claimed_alert} (want 0x{expected:04x})"
            )
    elif decode_connection_close(code)["kind"] == "unknown":
        out.append(
            f"CONNECTION_CLOSE code 0x{code:04x} is neither a transport "
            "error nor a TLS alert encoding"
        )
    return out


def _self_check() -> None:
    assert check_level_transition("initial", "handshake", 12)
    assert not check_level_transition("initial", "handshake", 0)
    assert check_client_initial(900)
    assert not check_client_initial(1200)
    assert encode_tls_alert(40) == 0x0128  # handshake_failure
    assert decode_connection_close(0x0128)["alert_description"] == 40
    assert not check_connection_close(0x0128, claimed_alert=40)
    print("quic_tls13_conformance self-check ok")


if __name__ == "__main__":
    _self_check()
