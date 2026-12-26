#!/usr/bin/env python3
"""Bloom-filter tail for large holder announcements (IDEA-0282, #22340).

A held-range announcement may swap its exact tail for a Bloom filter
without changing the announcement contract: members always test
present (no false negatives), non-members may false-positive at a
bounded rate, and the swap is only taken when the filter is actually
smaller than the exact tail it replaces.  Deterministic double
hashing over SHA-256 so every peer derives identical bit positions.
Refs #18437, #2056.
"""

from __future__ import annotations

import hashlib
import math
import sys

EXACT_ID_BYTES = 32  # one held id in the exact tail
MIN_BLOOM_HOLDINGS = 512  # below this the exact tail stays


def bloom_params(n, false_positive_rate=0.01):
    """Optimal (m bits, k hashes) for n items at the given FP rate."""
    if not isinstance(n, int) or n < 1:
        raise ValueError("n must be a positive int")
    if not 0 < false_positive_rate < 1:
        raise ValueError("false_positive_rate must be in (0, 1)")
    m = math.ceil(-n * math.log(false_positive_rate) / (math.log(2) ** 2))
    k = max(1, round((m / n) * math.log(2)))
    return m, k


def _positions(item, m, k):
    digest = hashlib.sha256(item).digest()
    h1 = int.from_bytes(digest[:8], "big")
    h2 = int.from_bytes(digest[8:16], "big") or 1
    return [(h1 + i * h2) % m for i in range(k)]


class BloomTail:
    """Bloom filter over held ids (bytes)."""

    def __init__(self, m, k):
        if m < 1 or k < 1:
            raise ValueError("m and k must be positive")
        self.m, self.k = m, k
        self.bits = bytearray((m + 7) // 8)
        self.count = 0

    @classmethod
    def build(cls, items, false_positive_rate=0.01):
        items = list(items)
        m, k = bloom_params(max(1, len(items)), false_positive_rate)
        tail = cls(m, k)
        for item in items:
            tail.add(item)
        return tail

    def add(self, item):
        for pos in _positions(item, self.m, self.k):
            self.bits[pos // 8] |= 1 << (pos % 8)
        self.count += 1

    def __contains__(self, item):
        return all(
            self.bits[pos // 8] >> (pos % 8) & 1
            for pos in _positions(item, self.m, self.k)
        )

    def encoded_size(self):
        return len(self.bits) + 8  # bits + (m, k) header


def choose_tail(n, false_positive_rate=0.01):
    """Decide exact vs bloom tail for n holdings, with the sizes."""
    if not isinstance(n, int) or n < 0:
        raise ValueError("n must be a non-negative int")
    exact = n * EXACT_ID_BYTES
    if n < MIN_BLOOM_HOLDINGS:
        return {
            "kind": "exact",
            "exact_bytes": exact,
            "reason": "below bloom threshold",
        }
    m, k = bloom_params(n, false_positive_rate)
    bloom = (m + 7) // 8 + 8
    if bloom >= exact:
        return {
            "kind": "exact",
            "exact_bytes": exact,
            "bloom_bytes": bloom,
            "reason": "bloom not smaller",
        }
    return {
        "kind": "bloom",
        "exact_bytes": exact,
        "bloom_bytes": bloom,
        "m": m,
        "k": k,
        "reason": "bloom smaller than exact tail",
    }


def main(argv=None):
    items = [f"held-{i}".encode() for i in range(2000)]
    tail = BloomTail.build(items)
    assert all(item in tail for item in items)
    print(
        f"n=2000 m={tail.m} k={tail.k} bytes={tail.encoded_size()} "
        f"choice={choose_tail(2000)['kind']}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
