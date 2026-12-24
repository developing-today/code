#!/usr/bin/env python3
"""PostgreSQL wait-event / idle-transaction guard (#25022).

OLTP roles must carry a bounded non-zero
``idle_in_transaction_session_timeout`` so a forgotten open
transaction cannot pin snapshots and locks forever, and
monitoring must read ``pg_stat_activity.wait_event_type`` /
``wait_event`` (Lock, LWLock, BufferPin, ...) instead of
the legacy boolean ``waiting`` column removed in
PostgreSQL 9.6.  Alert coverage must name the wait types it
pages on and sampling must be frequent enough to see them.
Pure decision core; live pool/role audit stays with the
umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass, field

REQUIRED_WAIT_TYPES = ("Lock", "LWLock", "BufferPin")
MAX_IDLE_TXN_SECONDS = 3600
MAX_SAMPLE_INTERVAL_SECONDS = 60


@dataclass(frozen=True)
class Role:
    name: str
    idle_in_transaction_timeout_s: object = 300  # None = unset
    monitoring_uses_wait_event: bool = True
    monitoring_uses_legacy_waiting: bool = False
    alert_wait_types: tuple = field(
        default_factory=lambda: REQUIRED_WAIT_TYPES)
    sample_interval_s: int = 15


def validate(roles) -> list:
    findings = []
    for role in roles:
        timeout = role.idle_in_transaction_timeout_s
        if timeout is None or timeout == 0:
            findings.append(
                f"{role.name}: idle_in_transaction_session_"
                f"timeout must be set to a bounded non-zero "
                f"value, not disabled/unset")
        elif timeout < 0 or timeout > MAX_IDLE_TXN_SECONDS:
            findings.append(
                f"{role.name}: idle_in_transaction_session_"
                f"timeout {timeout}s exceeds the "
                f"{MAX_IDLE_TXN_SECONDS}s bound")
        if not role.monitoring_uses_wait_event:
            findings.append(
                f"{role.name}: monitoring must inspect "
                f"pg_stat_activity.wait_event_type/wait_event")
        if role.monitoring_uses_legacy_waiting:
            findings.append(
                f"{role.name}: legacy boolean 'waiting' was "
                f"removed in PostgreSQL 9.6; use wait_event")
        missing = [t for t in REQUIRED_WAIT_TYPES
                   if t not in role.alert_wait_types]
        if missing:
            findings.append(
                f"{role.name}: alert coverage misses wait "
                f"types {missing}")
        if not (0 < role.sample_interval_s
                <= MAX_SAMPLE_INTERVAL_SECONDS):
            findings.append(
                f"{role.name}: pg_stat_activity sampling every "
                f"{role.sample_interval_s}s cannot see transient "
                f"waits; bound is "
                f"{MAX_SAMPLE_INTERVAL_SECONDS}s")
    return findings


def _self_check() -> None:
    assert validate([Role("app")]) == []
    assert validate([Role("app", idle_in_transaction_timeout_s=0)])
    assert validate([Role("app", monitoring_uses_legacy_waiting=True)])
    print("pg_wait_event_guard self-check ok")


if __name__ == "__main__":
    _self_check()
