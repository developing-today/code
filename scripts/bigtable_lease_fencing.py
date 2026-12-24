#!/usr/bin/env python3
"""Bigtable-style lease-fenced partition ownership template (#26505).

Design-checklist model covering the three mechanisms the issue names:

* Chubby-style session-lease fencing: a tablet (partition) has at most one
  lease holder; takeover after expiry bumps a monotonic epoch, and every
  write must present the current epoch -- a stale holder's writes are
  fenced even if it never noticed losing the lease.
* Self-termination on lock loss: a holder whose lease has expired or whose
  epoch is no longer current must stop serving (``must_stop``), rather
  than waiting to be fenced by the storage layer.
* Three-level cached tablet metadata (root -> META -> tablet) routing off
  the master hot path: lookups are served from cache within TTL and only
  cache misses/expiry reach the master; a stale-epoch response invalidates
  the cached entry instead of routing writes to a fenced owner.

Refs #21513; source supplement
research-supplement-bigtable-osdi06-21513-b239-v1.
"""

from __future__ import annotations

import json
from dataclasses import dataclass


@dataclass
class Lease:
    tablet: str
    holder: str
    epoch: int
    expires_at: float


class LeaseManager:
    def __init__(self) -> None:
        self._leases: dict[str, Lease] = {}
        self._epochs: dict[str, int] = {}

    def acquire(
        self, tablet: str, holder: str, *, now: float, ttl: float
    ) -> Lease | None:
        current = self._leases.get(tablet)
        if current is not None and current.expires_at > now:
            if current.holder == holder:
                current.expires_at = now + ttl
                return current
            return None  # contended: live lease held by someone else
        epoch = self._epochs.get(tablet, 0) + 1
        self._epochs[tablet] = epoch
        lease = Lease(tablet=tablet, holder=holder, epoch=epoch,
                      expires_at=now + ttl)
        self._leases[tablet] = lease
        return lease

    def renew(self, lease: Lease, *, now: float, ttl: float) -> bool:
        current = self._leases.get(lease.tablet)
        if current is None or current.epoch != lease.epoch:
            return False
        if current.expires_at <= now:
            return False  # already lapsed; must re-acquire (new epoch)
        current.expires_at = now + ttl
        lease.expires_at = current.expires_at
        return True

    def check_write(self, tablet: str, holder: str, epoch: int,
                    *, now: float) -> bool:
        current = self._leases.get(tablet)
        return (
            current is not None
            and current.holder == holder
            and current.epoch == epoch
            and current.expires_at > now
        )

    def must_stop(self, lease: Lease, *, now: float) -> bool:
        """Self-termination rule: stop serving on any doubt about the lease."""
        return not self.check_write(
            lease.tablet, lease.holder, lease.epoch, now=now
        )


@dataclass
class _CacheEntry:
    owner: str
    epoch: int
    fetched_at: float


class MetadataRouter:
    """Root/META/tablet three-level cache; master only on miss or expiry."""

    def __init__(self, master: dict[str, tuple[str, int]], *,
                 ttl: float = 60.0) -> None:
        self._master = master  # tablet -> (owner, epoch), the slow path
        self._ttl = ttl
        self._cache: dict[str, _CacheEntry] = {}
        self.master_lookups = 0

    def lookup(self, tablet: str, *, now: float) -> tuple[str, int] | None:
        entry = self._cache.get(tablet)
        if entry is not None and now - entry.fetched_at < self._ttl:
            return entry.owner, entry.epoch
        self.master_lookups += 1
        found = self._master.get(tablet)
        if found is None:
            self._cache.pop(tablet, None)
            return None
        owner, epoch = found
        self._cache[tablet] = _CacheEntry(owner, epoch, now)
        return owner, epoch

    def invalidate_if_stale(self, tablet: str, seen_epoch: int) -> bool:
        """A response carrying a newer epoch evicts the cached route."""
        entry = self._cache.get(tablet)
        if entry is not None and seen_epoch > entry.epoch:
            del self._cache[tablet]
            return True
        return False


def main() -> int:
    manager = LeaseManager()
    lease = manager.acquire("tablet-1", "server-a", now=0.0, ttl=30.0)
    print(json.dumps({"holder": lease.holder, "epoch": lease.epoch}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
