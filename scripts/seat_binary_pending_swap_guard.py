#!/usr/bin/env python3
"""Pending-swap reporting policy core (#18344, U5).

Bounded slice: a fetched pinned seat binary that cannot swap yet (running
or refreshing service) is queued as pending, never forced. This guard
judges the pending-swap record: checksum verified before queueing, the
secrets broker never restarted during a refresh, prior binary retained
until post-swap health succeeds, and a pending swap reported stale rather
than silently forgotten. Live wiring stays open.
"""

from __future__ import annotations

import sys

MAX_PENDING_AGE_SECONDS = 7 * 86_400
PINNED_BINARIES = {"fleet", "tailscale", "tailscaled", "bws", "op", "restic"}


def _bad_int(v) -> bool:
    return not isinstance(v, int) or isinstance(v, bool)


def validate_pending_swap(record: dict) -> list[str]:
    findings: list[str] = []
    name = record.get("binary")
    if name not in PINNED_BINARIES:
        findings.append(f"pending swap for unpinned binary {name!r} refused")
    if not record.get("checksum_verified"):
        findings.append("pinned build must be checksum-verified before queueing")
    if record.get("swap_forced_during_refresh"):
        findings.append("never force a swap while the service is refreshing")
    if name == "bws" and record.get("broker_restarted_during_refresh"):
        findings.append("secrets broker must never restart during a refresh")
    if not record.get("prior_binary_retained"):
        findings.append("prior binary retained until post-swap health succeeds")
    if record.get("prior_discarded_before_health"):
        findings.append("prior binary discarded before health check passed")
    age = record.get("pending_age_seconds")
    if _bad_int(age) or age < 0:
        findings.append("pending_age_seconds must be a non-negative integer")
    elif age > MAX_PENDING_AGE_SECONDS and not record.get("stale_reported"):
        findings.append("pending swap older than 7d must be reported stale")
    if not record.get("safe_window_declared"):
        findings.append("swap needs a declared safe restart window")
    if record.get("installed_version") == record.get("pinned_version"):
        findings.append("pending swap where installed already equals pin is noise")
    return findings


def _self_check() -> int:
    rec = {
        "binary": "fleet",
        "checksum_verified": True,
        "prior_binary_retained": True,
        "pending_age_seconds": 3600,
        "safe_window_declared": True,
        "installed_version": "1.0",
        "pinned_version": "1.1",
    }
    assert validate_pending_swap(rec) == []
    assert validate_pending_swap(dict(rec, checksum_verified=False))
    assert validate_pending_swap(
        dict(rec, binary="bws", broker_restarted_during_refresh=True)
    )
    print("seat_binary_pending_swap_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
