#!/usr/bin/env python3
"""Waiting-pool total cap against Sybil floods (#22173, IDEA-0116).

The event-store waiting pool holds rows for not-yet-known recipients.
Without a *total* cap, a Sybil flood -- many senders, each staying
under any per-sender limit -- grows memory and disk without bound.
This policy bounds the pool three ways at once: total rows, total
bytes, and a per-sender sub-cap. Admission at the cap evicts the
oldest unauthenticated rows first (authenticated rows are never
evicted to make room for unauthenticated ones; if nothing may be
evicted, the new row is refused). Restore-on-open pruning drops
expired rows first, then oldest-first until the pool is back under
every cap, so a pool persisted during a flood reopens bounded.
Pure policy core; event-store wiring remains on #22173.
"""

import sys

DEFAULT_MAX_ROWS = 10000
DEFAULT_MAX_BYTES = 64 * 1024 * 1024
DEFAULT_PER_SENDER = 100
DEFAULT_TTL_SECONDS = 7 * 24 * 3600


class WaitingPool:
    def __init__(
        self,
        max_rows=DEFAULT_MAX_ROWS,
        max_bytes=DEFAULT_MAX_BYTES,
        per_sender=DEFAULT_PER_SENDER,
        ttl=DEFAULT_TTL_SECONDS,
    ):
        if min(max_rows, max_bytes, per_sender, ttl) <= 0:
            raise ValueError("caps and ttl must be positive")
        self.max_rows = max_rows
        self.max_bytes = max_bytes
        self.per_sender = per_sender
        self.ttl = ttl
        self.rows = []  # dicts: sender, size, at, authenticated
        self._bytes = 0
        self._per_sender = {}

    def _drop(self, row):
        self.rows.remove(row)
        self._bytes -= row["size"]
        self._per_sender[row["sender"]] -= 1
        if self._per_sender[row["sender"]] == 0:
            del self._per_sender[row["sender"]]

    def _fits(self, size):
        return (
            len(self.rows) + 1 <= self.max_rows and self._bytes + size <= self.max_bytes
        )

    def admit(self, sender, size, now, authenticated=False):
        """Returns (True, evicted_count) or (False, reason)."""
        if not sender or not isinstance(size, int) or size <= 0:
            return False, "sender and positive size are required"
        if size > self.max_bytes:
            return False, "row larger than total byte cap"
        if self._per_sender.get(sender, 0) >= self.per_sender:
            return False, "per-sender cap reached"
        evicted = 0
        while not self._fits(size):
            victim = next((r for r in self.rows if not r["authenticated"]), None)
            if victim is None:
                return False, "pool full of authenticated rows"
            if authenticated is False and victim["at"] > now:
                return False, "pool full"
            self._drop(victim)
            evicted += 1
        self.rows.append(
            {
                "sender": sender,
                "size": size,
                "at": now,
                "authenticated": bool(authenticated),
            }
        )
        self._bytes += size
        self._per_sender[sender] = self._per_sender.get(sender, 0) + 1
        return True, evicted

    def prune_on_open(self, now):
        """Restore-on-open: expired first, then oldest until under caps.

        Returns the number of rows pruned. Authenticated rows are
        pruned only by expiry, never by cap pressure alone unless no
        unauthenticated rows remain.
        """
        pruned = 0
        for row in [r for r in self.rows if now - r["at"] > self.ttl]:
            self._drop(row)
            pruned += 1
        while len(self.rows) > self.max_rows or self._bytes > self.max_bytes:
            victim = next((r for r in self.rows if not r["authenticated"]), None)
            if victim is None:
                victim = self.rows[0]
            self._drop(victim)
            pruned += 1
        return pruned

    def stats(self):
        return {
            "rows": len(self.rows),
            "bytes": self._bytes,
            "senders": len(self._per_sender),
        }


def _self_check():
    pool = WaitingPool(max_rows=3, max_bytes=1000, per_sender=2, ttl=60)
    for i in range(3):
        ok, _ = pool.admit(f"s{i}", 10, now=100 + i)
        assert ok
    ok, evicted = pool.admit("s3", 10, now=200)
    assert ok and evicted == 1 and pool.stats()["rows"] == 3
    assert pool.prune_on_open(now=200 + 61) == 3
    print("waiting_pool_cap self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
