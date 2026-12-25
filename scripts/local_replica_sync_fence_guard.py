#!/usr/bin/env python3
"""Guard for the local coordination replica (#8583).

The replica keeps coordination working while the primary database is
down, but writes are fenced: a stale fence never writes, lag is bounded
and reported, conflicts are named (never silent last-writer-wins on
claims), and every sync carries a receipt.
"""

from __future__ import annotations

MAX_LAG_SECONDS = 300


def check_replica(record: dict) -> list[str]:
    findings: list[str] = []
    fence = record.get("fence")
    write_fence = record.get("last_write_fence")
    if fence is None or write_fence is None:
        findings.append("replica fence state is unrecorded")
    elif write_fence < fence:
        findings.append(
            f"stale fence {write_fence} wrote under current fence {fence}"
        )
    lag = record.get("lag_seconds")
    if lag is None or lag > MAX_LAG_SECONDS:
        findings.append(f"replica lag exceeds {MAX_LAG_SECONDS}s or is unmeasured")
    if record.get("primary_down") and not record.get("degraded_mode_named"):
        findings.append("primary-down degraded mode must be named to callers")
    if (record.get("conflicts") or 0) > 0 and not record.get("conflicts_named"):
        findings.append("sync conflicts must be named, never silent last-writer-wins")
    if record.get("claim_conflict_lww"):
        findings.append("claim conflicts must never resolve by last-writer-wins")
    if not record.get("last_sync_receipt"):
        findings.append("last replica sync has no receipt")
    return findings


def _good() -> dict:
    return {
        "fence": 7,
        "last_write_fence": 7,
        "lag_seconds": 12,
        "primary_down": False,
        "conflicts": 0,
        "last_sync_receipt": "sync-r1",
    }


if __name__ == "__main__":
    assert check_replica(_good()) == []
    print("local_replica_sync_fence_guard self-check OK")
