#!/usr/bin/env python3
"""Thundering-herd-proof namespace resolution core (#22006, IDEA-0629).

Pure mechanisms only: deterministic +/-20% jittered lease refresh,
bounded negative caching (LRU, byte ceiling), singleflight request
coalescing, signed-snapshot digest verification, and offline
local-petname fallback with explicit staleness badges. Distribution
(R2/CDN/iroh-blobs) and hub wiring stay with the umbrella.
"""

import hashlib
import json
from collections import OrderedDict

MAX_NEGATIVE_BYTES = 16 * 1024 * 1024
_ENTRY_OVERHEAD = 32


def _fraction(key):
    digest = hashlib.sha256(key.encode()).digest()
    return int.from_bytes(digest[:8], "big") / float(1 << 64)


def jittered_refresh(lease_seconds, key):
    """Seconds until lease refresh: refresh at 80% of the lease,
    jittered deterministically by key within +/-20% so a fleet that
    leased together does not refresh together. Always strictly
    before expiry (0.8 * 1.2 = 0.96 of the lease at most)."""
    if lease_seconds <= 0:
        raise ValueError("lease_seconds must be positive")
    jitter = (_fraction(key) * 2.0 - 1.0) * 0.20
    return lease_seconds * 0.8 * (1.0 + jitter)


class NegativeCache:
    """Bounded LRU for negative answers (name -> expiry). Byte
    accounting includes per-entry overhead; oversize entries are
    refused rather than evicting everything."""

    def __init__(self, max_bytes=MAX_NEGATIVE_BYTES):
        if max_bytes <= 0:
            raise ValueError("max_bytes must be positive")
        self.max_bytes = max_bytes
        self._entries = OrderedDict()  # name -> (expires_at, size)
        self._bytes = 0

    @staticmethod
    def _size(name):
        return len(name.encode()) + _ENTRY_OVERHEAD

    def put(self, name, now, ttl):
        size = self._size(name)
        if size > self.max_bytes or ttl <= 0:
            return False
        if name in self._entries:
            self._bytes -= self._entries.pop(name)[1]
        while self._bytes + size > self.max_bytes:
            _, (_, evicted) = self._entries.popitem(last=False)
            self._bytes -= evicted
        self._entries[name] = (now + ttl, size)
        self._bytes += size
        return True

    def is_negative(self, name, now):
        entry = self._entries.get(name)
        if entry is None:
            return False
        if now >= entry[0]:
            self._bytes -= self._entries.pop(name)[1]
            return False
        self._entries.move_to_end(name)
        return True

    @property
    def bytes_used(self):
        return self._bytes

    def __len__(self):
        return len(self._entries)


def coalesce(requests):
    """Singleflight plan for (name, requester) pairs: one leader
    fetch per distinct name, every requester attached to it, in
    first-seen order. Duplicate requesters collapse."""
    plan = {}
    for name, requester in requests:
        bucket = plan.setdefault(name, [])
        if requester not in bucket:
            bucket.append(requester)
    return plan


def snapshot_digest(snapshot):
    """Content digest of a curated namespace snapshot (canonical
    JSON), the value a signature over the snapshot must cover."""
    payload = json.dumps(snapshot, sort_keys=True, separators=(",", ":"))
    return "sha256:" + hashlib.sha256(payload.encode()).hexdigest()


def verify_snapshot(snapshot, expected_digest):
    return snapshot_digest(snapshot) == expected_digest


def resolve_offline(name, petnames, snapshot, snapshot_age, max_stale):
    """Offline fallback during an upstream outage: local petnames win
    over the curated snapshot; either answer carries an explicit
    staleness badge once the snapshot is older than max_stale.
    Returns None when neither source knows the name."""
    stale = snapshot_age > max_stale
    if name in petnames:
        return {
            "name": name,
            "target": petnames[name],
            "source": "petname",
            "stale": stale,
        }
    if name in snapshot:
        return {
            "name": name,
            "target": snapshot[name],
            "source": "snapshot",
            "stale": stale,
        }
    return None


if __name__ == "__main__":
    refresh = jittered_refresh(100.0, "hub-a")
    assert 64.0 <= refresh <= 96.0
    cache = NegativeCache(max_bytes=128)
    assert cache.put("missing.example", now=0.0, ttl=60.0)
    assert cache.is_negative("missing.example", now=30.0)
    assert not cache.is_negative("missing.example", now=61.0)
    snap = {"alice": "id:1"}
    assert verify_snapshot(snap, snapshot_digest(snap))
    print("namespace_resolution: ok")
