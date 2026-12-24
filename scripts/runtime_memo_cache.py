#!/usr/bin/env python3
"""RuntimeMemoCache pure core (#21997, IDEA-0617).

Domain-separated content-ID memoization across levels L1-L6 with
fuel-bounded sharing, singleflight deduplication, and zero-trust
verification of stored results on every hit. The host swaps the
BLAKE2b stand-in digest for BLAKE3 and wires the levels to
id-worlds; this module pins the keying/sharing/refusal semantics.
"""

from __future__ import annotations

import hashlib
import hmac
from dataclasses import dataclass, field

LEVELS = ("L1", "L2", "L3", "L4", "L5", "L6")
# L4 entries are viewer-scoped causal cuts: never shared across viewers.
VIEWER_SCOPED = frozenset({"L4"})


def _digest(domain: bytes, payload: bytes) -> bytes:
    return hashlib.blake2b(
        payload, digest_size=32, person=domain[:8].ljust(8, b"\0")
    ).digest()


def memo_key(
    level: str, domain: str, input_bytes: bytes, viewer: str | None = None
) -> bytes:
    """Content ID for one memo entry. Level and domain are separated so
    identical inputs at different levels/domains never collide; L4
    additionally binds the viewer and refuses an unscoped key."""
    if level not in LEVELS:
        raise ValueError(f"unknown memo level {level!r}")
    if not domain:
        raise ValueError("domain must be named")
    if level in VIEWER_SCOPED and not viewer:
        raise ValueError(f"{level} entries require a viewer scope")
    if level not in VIEWER_SCOPED and viewer:
        raise ValueError(f"{level} entries must not carry a viewer scope")
    material = b"\x00".join(
        [level.encode(), domain.encode(), (viewer or "").encode(), input_bytes]
    )
    return _digest(b"id-memo1", material)


@dataclass
class _Entry:
    result: bytes
    result_digest: bytes
    fuel_spent: int


@dataclass
class RuntimeMemoCache:
    max_entries: int = 1024
    max_bytes: int = 1 << 20
    _entries: dict[bytes, _Entry] = field(default_factory=dict)
    _inflight: set[bytes] = field(default_factory=set)
    _bytes: int = 0

    def begin(self, key: bytes) -> str:
        """Singleflight admission: 'hit' data is via get(); here a caller
        either becomes the single computer ('compute') or joins the
        in-flight computation ('join') instead of duplicating work."""
        if key in self._entries:
            return "hit"
        if key in self._inflight:
            return "join"
        self._inflight.add(key)
        return "compute"

    def get(self, key: bytes, caller_fuel_limit: int) -> bytes | None:
        """Zero-trust hit: the stored result is re-digested and compared
        before use, and an entry is shareable only when its recorded
        fuel_spent fits the caller's fuel limit. A digest mismatch
        evicts the entry and reports a miss, never the bad bytes."""
        entry = self._entries.get(key)
        if entry is None:
            return None
        if not hmac.compare_digest(
            _digest(b"id-memoR", entry.result), entry.result_digest
        ):
            self._evict(key)
            return None
        if entry.fuel_spent > caller_fuel_limit:
            return None
        # Refresh LRU position.
        self._entries[key] = self._entries.pop(key)
        return entry.result

    def put(self, key: bytes, result: bytes, fuel_spent: int) -> bool:
        """Store a computed result. Refuses (returns False, stores
        nothing) when the single result exceeds the byte cap; evicts
        least-recently-used entries to fit entry/byte caps. In-flight
        keys are never eviction candidates (they hold no entry yet)."""
        self._inflight.discard(key)
        if fuel_spent < 0:
            raise ValueError("fuel_spent must be non-negative")
        if len(result) > self.max_bytes:
            return False
        old = self._entries.pop(key, None)
        if old is not None:
            self._bytes -= len(old.result)
        while self._entries and (
            len(self._entries) + 1 > self.max_entries
            or self._bytes + len(result) > self.max_bytes
        ):
            self._evict(next(iter(self._entries)))
        self._entries[key] = _Entry(result, _digest(b"id-memoR", result), fuel_spent)
        self._bytes += len(result)
        return True

    def abort(self, key: bytes) -> None:
        """Release a singleflight slot after a failed computation so a
        later caller can become the computer."""
        self._inflight.discard(key)

    def _evict(self, key: bytes) -> None:
        entry = self._entries.pop(key, None)
        if entry is not None:
            self._bytes -= len(entry.result)

    def __len__(self) -> int:
        return len(self._entries)


def _self_check() -> None:
    cache = RuntimeMemoCache(max_entries=2, max_bytes=64)
    key = memo_key("L1", "pure", b"input")
    assert cache.begin(key) == "compute"
    assert cache.begin(key) == "join"
    assert cache.put(key, b"result", fuel_spent=10)
    assert cache.get(key, caller_fuel_limit=10) == b"result"
    assert cache.get(key, caller_fuel_limit=9) is None
    print("runtime_memo_cache self-check ok")


if __name__ == "__main__":
    _self_check()
