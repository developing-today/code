#!/usr/bin/env python3
"""mDNS responder conformance model (RFC 6762, #27337).

Pure-core checks for the responder rules named in the issue:
- link-local source-address filtering (169.254.0.0/16, fe80::/10),
- TTL / Hop-Limit must be 255 on received packets,
- probing: 3 probes at 250 ms intervals before claiming a name,
- conflict rate brake: at most 15 conflicts per 10 s window, after
  which probing backs off instead of storming the link.
"""
from __future__ import annotations

import ipaddress
import sys

PROBE_COUNT = 3
PROBE_INTERVAL_MS = 250
CONFLICT_LIMIT = 15
CONFLICT_WINDOW_S = 10.0


def is_link_local(addr: str) -> bool:
    try:
        ip = ipaddress.ip_address(addr)
    except ValueError:
        return False
    return ip.is_link_local


def accept_packet(source_addr: str, ttl: int) -> tuple[bool, str]:
    """RFC 6762 §11: ignore non-link-local sources and TTL != 255."""
    if not is_link_local(source_addr):
        return False, f"source {source_addr!r} is not link-local"
    if ttl != 255:
        return False, f"TTL/Hop-Limit {ttl} != 255"
    return True, "ok"


def probe_schedule(start_ms: int = 0) -> list[int]:
    """Timestamps (ms) of the 3 pre-claim probes, 250 ms apart."""
    return [start_ms + i * PROBE_INTERVAL_MS for i in range(PROBE_COUNT)]


class ConflictBrake:
    """15 conflicts in any rolling 10 s window trips the brake."""

    def __init__(self) -> None:
        self._events: list[float] = []

    def record_conflict(self, now_s: float) -> bool:
        """Record a conflict; return True if probing may continue."""
        self._events = [t for t in self._events
                        if now_s - t < CONFLICT_WINDOW_S]
        self._events.append(now_s)
        return len(self._events) <= CONFLICT_LIMIT

    def braked(self, now_s: float) -> bool:
        recent = [t for t in self._events if now_s - t < CONFLICT_WINDOW_S]
        return len(recent) > CONFLICT_LIMIT


def main() -> int:
    ok, _ = accept_packet("169.254.1.2", 255)
    print("mdns_responder_conformance self-check:",
          "ok" if ok and probe_schedule() == [0, 250, 500] else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
