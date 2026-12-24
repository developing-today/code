#!/usr/bin/env python3
"""Outbound ws.connect capability policy core (#21547 slice).

Pure admission decisions for the capability-gated WebSocket client:
exact host[:port] allowlist (wildcards refused), wss by default (plain ws
only for loopback or an explicitly plain allowlist entry), subprotocol
negotiation, frame/reassembly caps, and idle-timeout bounds. The executor
itself stays on the umbrella.
"""
from __future__ import annotations

import json
import re
import sys

MAX_FRAME_BYTES = 1 << 20          # 1 MiB per frame
MAX_MESSAGE_BYTES = 4 << 20        # 4 MiB reassembled
IDLE_TIMEOUT_RANGE = (5, 600)      # seconds
_HOST = re.compile(r"^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)*$")


def parse_allowlist(entries) -> list:
    out = []
    for e in entries:
        if not isinstance(e, str) or "*" in e:
            raise ValueError(f"allowlist entry must be exact host[:port]: {e!r}")
        plain = e.endswith("!plain")
        hostport = e[:-len("!plain")] if plain else e
        host, sep, port = hostport.partition(":")
        host = host.lower()
        if not _HOST.match(host) and host not in ("localhost",):
            raise ValueError(f"invalid allowlist host: {e!r}")
        port_num = None
        if sep:
            if not port.isdigit() or not 1 <= int(port) <= 65535:
                raise ValueError(f"invalid allowlist port: {e!r}")
            port_num = int(port)
        out.append({"host": host, "port": port_num, "plain": plain})
    return out


def admit(url_host: str, url_port, scheme: str, allowlist) -> dict:
    if scheme not in ("ws", "wss"):
        raise ValueError(f"scheme must be ws or wss: {scheme!r}")
    host = url_host.lower()
    for entry in parse_allowlist(allowlist):
        if entry["host"] != host:
            continue
        if entry["port"] is not None and entry["port"] != url_port:
            continue
        if scheme == "ws" and not entry["plain"] and host != "localhost":
            return {"admit": False, "reason": "plain ws requires !plain entry"}
        return {"admit": True, "host": host, "scheme": scheme}
    return {"admit": False, "reason": "host not allowlisted"}


def negotiate_subprotocol(offered, allowed):
    """First client-offered protocol the server allows; None = no subprotocol."""
    for proto in offered:
        if proto in allowed:
            return proto
    return None


def check_frame(frame_bytes: int, reassembled_bytes: int) -> dict:
    if frame_bytes < 0 or reassembled_bytes < 0:
        raise ValueError("negative size")
    if frame_bytes > MAX_FRAME_BYTES:
        return {"ok": False, "reason": "frame exceeds cap"}
    if reassembled_bytes > MAX_MESSAGE_BYTES:
        return {"ok": False, "reason": "message exceeds reassembly cap"}
    return {"ok": True}


def idle_timeout(requested) -> int:
    lo, hi = IDLE_TIMEOUT_RANGE
    if isinstance(requested, bool) or not isinstance(requested, int):
        raise ValueError("idle timeout must be integer seconds")
    return max(lo, min(hi, requested))


def self_check() -> dict:
    assert admit("example.com", 443, "wss", ["example.com"])["admit"]
    assert not admit("example.com", 80, "ws", ["example.com"])["admit"]
    assert admit("localhost", 8080, "ws", ["localhost"])["admit"]
    assert not admit("evil.example.com", 443, "wss", ["example.com"])["admit"]
    assert negotiate_subprotocol(["chat", "super"], ["super"]) == "super"
    return {"ok": True}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
