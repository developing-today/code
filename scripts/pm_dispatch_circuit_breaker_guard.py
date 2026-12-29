#!/usr/bin/env python3
"""pm-dispatch circuit breaker guard (#6992).

Repeated upstream 502s must open a breaker instead of hammering:
bounded consecutive failures, a single half-open probe, sync
staleness alerted, and recovery only on a proven success.
Pure core; upstream repair stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Breaker:
    endpoint: str
    consecutive_502: int = 0
    breaker_open: bool = False
    half_open_probes: int = 0
    sync_stale_days: float = 0.0
    stale_alerted: bool = False
    recovered: bool = False
    recovery_probe_success: bool = False
    retry_after_honored: bool = True


def validate(items) -> list:
    f = []
    for b in items:
        p = f"{b.endpoint}:"
        if b.consecutive_502 >= 3 and not b.breaker_open:
            f.append(f"{p} breaker must open after >=3 consecutive 502s")
        if b.half_open_probes > 1:
            f.append(f"{p} half-open allows a single probe, got {b.half_open_probes}")
        if b.sync_stale_days > 1 and not b.stale_alerted:
            f.append(f"{p} sync stale >1d must be alerted")
        if b.recovered and not b.recovery_probe_success:
            f.append(f"{p} recovery requires a successful probe, not elapsed time")
        if not b.retry_after_honored:
            f.append(f"{p} Retry-After must be honored while breaker is open")
        if b.consecutive_502 < 0:
            f.append(f"{p} consecutive_502 cannot be negative")
    return f


def _sound():
    return Breaker("/v1/sessions", 5, True, 1, 2.0, True, False, False, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Breaker("/v1/tasks", 9)])
    print("pm_dispatch_circuit_breaker_guard self-check OK")


if __name__ == "__main__":
    _self_check()
