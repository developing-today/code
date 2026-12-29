#!/usr/bin/env python3
"""Maglev consistent-hashing lookup table (#25956, NSDI 2016).

Each backend gets a permutation of the prime-sized table ``M``
(offset/skip derived from a hash of its name); backends take turns
claiming their next unclaimed permutation slot.  Properties pinned
by the tests: every slot is filled (coverage), per-backend counts
differ by at most one (balance), and removing one backend only
remaps roughly that backend's share (minimal disruption).
"""

from __future__ import annotations

import hashlib
from collections import Counter


def is_prime(n: int) -> bool:
    if n < 2:
        return False
    if n % 2 == 0:
        return n == 2
    factor = 3
    while factor * factor <= n:
        if n % factor == 0:
            return False
        factor += 2
    return True


def permutation(name: str, m: int) -> list[int]:
    """Maglev permutation: (offset + i * skip) mod m, skip coprime to m."""
    digest = hashlib.sha256(name.encode()).digest()
    offset = int.from_bytes(digest[:8], "big") % m
    skip = int.from_bytes(digest[8:16], "big") % (m - 1) + 1
    return [(offset + i * skip) % m for i in range(m)]


def build_table(backends: list[str], m: int) -> list[str]:
    if not backends:
        raise ValueError("at least one backend is required")
    if len(set(backends)) != len(backends):
        raise ValueError("backend names must be unique")
    if not is_prime(m):
        raise ValueError(f"table size {m} is not prime")
    if m < len(backends):
        raise ValueError("table size must be at least the backend count")
    perms = {name: permutation(name, m) for name in backends}
    next_index = {name: 0 for name in backends}
    table: list[str | None] = [None] * m
    filled = 0
    while filled < m:
        for name in backends:
            if filled >= m:
                break
            perm = perms[name]
            idx = next_index[name]
            while table[perm[idx]] is not None:
                idx += 1
            table[perm[idx]] = name
            next_index[name] = idx + 1
            filled += 1
    return [slot for slot in table if slot is not None]


def balance(table: list[str]) -> dict[str, int]:
    return dict(Counter(table))


def remap_ratio(old: list[str], new: list[str]) -> float:
    """Fraction of slots whose backend changed between two tables."""
    if len(old) != len(new) or not old:
        raise ValueError("tables must be non-empty and the same size")
    changed = sum(1 for a, b in zip(old, new) if a != b)
    return changed / len(old)
