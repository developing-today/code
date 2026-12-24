#!/usr/bin/env python3
"""SpaceBank/Meter caps and jittered lease TTLs for id-lease (#22841).

Bounded policy core: every attenuated capability carries explicit
storage (SpaceBank) and compute/bandwidth (Meter) caps that can only
shrink under attenuation, and lease renewal instants are spread by a
deterministic jitter so mass reconnects do not renew in lockstep.
"""

from __future__ import annotations

import hashlib
import sys

CAP_FIELDS = ("storage_bytes", "compute_units", "bandwidth_bytes_per_sec")
MAX_TTL_SECONDS = 86_400
MIN_JITTER_FRACTION = 0.10


def validate_caps(caps: dict, parent: dict | None = None) -> list[str]:
    """Return findings; empty means the cap set is admissible."""
    findings: list[str] = []
    for field in CAP_FIELDS:
        value = caps.get(field)
        if value is None:
            findings.append(f"missing cap: {field} (unbounded pinning refused)")
            continue
        if not isinstance(value, int) or isinstance(value, bool) or value <= 0:
            findings.append(f"cap {field} must be a positive integer, got {value!r}")
            continue
        if parent is not None:
            parent_value = parent.get(field)
            if isinstance(parent_value, int) and value > parent_value:
                findings.append(
                    f"attenuation widened {field}: {value} > parent {parent_value}"
                )
    unknown = sorted(set(caps) - set(CAP_FIELDS))
    if unknown:
        findings.append(f"unknown cap fields refused: {', '.join(unknown)}")
    return findings


def jittered_renewal_offset(
    lease_id: str, ttl_seconds: int, jitter_fraction: float = 0.25
) -> int:
    """Deterministic offset in [0, ttl*jitter_fraction] for a lease id."""
    if ttl_seconds <= 0 or ttl_seconds > MAX_TTL_SECONDS:
        raise ValueError(f"ttl out of bounds: {ttl_seconds}")
    if jitter_fraction < MIN_JITTER_FRACTION or jitter_fraction > 1.0:
        raise ValueError(f"jitter fraction out of bounds: {jitter_fraction}")
    window = int(ttl_seconds * jitter_fraction)
    digest = hashlib.sha256(lease_id.encode("utf-8")).digest()
    return int.from_bytes(digest[:8], "big") % (window + 1)


def renewal_instant(
    lease_id: str, granted_at: int, ttl_seconds: int, jitter_fraction: float = 0.25
) -> int:
    """Renew at ttl - jitter so renewals spread before expiry."""
    return (
        granted_at
        + ttl_seconds
        - jittered_renewal_offset(lease_id, ttl_seconds, jitter_fraction)
    )


def storm_check(
    lease_ids: list[str],
    ttl_seconds: int,
    bucket_seconds: int = 60,
    max_share: float = 0.25,
) -> list[str]:
    """Flag if too many leases renew inside one bucket (renewal storm)."""
    if not lease_ids:
        return ["no leases supplied"]
    buckets: dict[int, int] = {}
    for lease_id in lease_ids:
        instant = renewal_instant(lease_id, 0, ttl_seconds)
        buckets[instant // bucket_seconds] = (
            buckets.get(instant // bucket_seconds, 0) + 1
        )
    worst = max(buckets.values())
    if worst / len(lease_ids) > max_share:
        return [
            f"renewal storm: {worst}/{len(lease_ids)} leases renew in one "
            f"{bucket_seconds}s bucket (max share {max_share})"
        ]
    return []


def _self_check() -> int:
    caps = {"storage_bytes": 1024, "compute_units": 10, "bandwidth_bytes_per_sec": 4096}
    assert validate_caps(caps) == []
    assert validate_caps(caps, dict(caps, storage_bytes=512))
    ids = [f"lease-{i}" for i in range(200)]
    assert storm_check(ids, 3600) == []
    print("spacebank_meter_lease_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
