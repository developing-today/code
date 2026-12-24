#!/usr/bin/env python3
"""RFC 7858 DNS-over-TLS guardrails — issue #27213.

Strict profile: port 853, TLS 1.2+, authenticated by SPKI pinset
with a primary and at least one backup pin (so rotation does not
brick clients), pins checked against their validity window, and no
silent fallback to plaintext DNS when DoT fails — fallback is an
explicit, logged policy decision, never a default.
"""
from __future__ import annotations

import base64
import binascii
from dataclasses import dataclass

DOT_PORT = 853
MIN_TLS = (1, 2)


class DotError(ValueError):
    pass


@dataclass(frozen=True)
class SpkiPin:
    spki_sha256_b64: str
    role: str  # "primary" | "backup"
    not_after: int  # epoch seconds

    def __post_init__(self) -> None:
        if self.role not in ("primary", "backup"):
            raise DotError(f"unknown pin role {self.role!r}")
        try:
            raw = base64.b64decode(self.spki_sha256_b64, validate=True)
        except (binascii.Error, ValueError):
            raise DotError("pin is not valid base64") from None
        if len(raw) != 32:
            raise DotError("SPKI pin must be a SHA-256 digest (32 bytes)")


@dataclass(frozen=True)
class DotEndpoint:
    host: str
    port: int
    pins: tuple[SpkiPin, ...]
    tls_version: tuple[int, int]
    plaintext_fallback: bool = False


def validate_endpoint(ep: DotEndpoint, *, now: int) -> None:
    if not ep.host or " " in ep.host:
        raise DotError("host must be a non-empty authentication domain name")
    if ep.port != DOT_PORT:
        raise DotError(f"strict DoT uses port {DOT_PORT} (got {ep.port})")
    if ep.tls_version < MIN_TLS:
        raise DotError("TLS version below 1.2")
    if ep.plaintext_fallback:
        raise DotError("plaintext fallback defeats DoT; refuse silent downgrade")
    if len(ep.pins) < 2:
        raise DotError("pinset needs a primary and at least one backup pin")
    roles = {p.role for p in ep.pins}
    if roles != {"primary", "backup"}:
        raise DotError("pinset must contain both primary and backup pins")
    digests = [p.spki_sha256_b64 for p in ep.pins]
    if len(set(digests)) != len(digests):
        raise DotError("duplicate pins do not provide rotation cover")
    live = [p for p in ep.pins if p.not_after > now]
    if not any(p.role == "primary" for p in live):
        raise DotError("no live primary pin")
    if not any(p.role == "backup" for p in live):
        raise DotError("no live backup pin; rotation would brick clients")


def check_presented_pin(ep: DotEndpoint, presented_b64: str, *, now: int) -> SpkiPin:
    validate_endpoint(ep, now=now)
    for pin in ep.pins:
        if pin.spki_sha256_b64 == presented_b64:
            if pin.not_after <= now:
                raise DotError("presented pin has expired")
            return pin
    raise DotError("presented SPKI does not match any pin (possible MITM)")


def _pin(byte: int, role: str, not_after: int) -> SpkiPin:
    return SpkiPin(base64.b64encode(bytes([byte]) * 32).decode(), role, not_after)


def _self_check() -> None:
    ep = DotEndpoint("dns.example.com", 853,
                     (_pin(1, "primary", 2000), _pin(2, "backup", 3000)),
                     (1, 3))
    validate_endpoint(ep, now=1000)
    presented = base64.b64encode(bytes([2]) * 32).decode()
    assert check_presented_pin(ep, presented, now=1000).role == "backup"
    try:
        validate_endpoint(DotEndpoint("dns.example.com", 53, ep.pins, (1, 3)), now=1000)
    except DotError:
        pass
    else:
        raise AssertionError("port 53 must be refused for strict DoT")
    print("dot_rfc7858_guard: ok")


if __name__ == "__main__":
    _self_check()
