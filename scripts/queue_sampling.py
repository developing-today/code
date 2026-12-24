#!/usr/bin/env python3
"""Queue selection: bounded exploration sampling core (code#9204).

Deterministic weighted sampling over ready items: priority sets the
weight, age adds a bounded boost so nothing starves forever, and a
small exploration share keeps low bands moving. Same seed + same
pool = same pick, so a draw is auditable after the fact.
"""
from __future__ import annotations
import hashlib
from dataclasses import dataclass

BASE = {"critical": 16.0, "high": 8.0, "normal": 2.0, "low": 1.0}
EXPLORE = 0.10               # share reserved for non-top bands
AGE_BOOST_CAP = 8.0          # aging can lift, never dominate critical
STARVE_H = 72.0              # past this, oldest wins outright

@dataclass(frozen=True)
class Item:
    id: int; band: str; age_h: float = 0.0; ready: bool = True

def weight(item):
    if item.band not in BASE:
        raise ValueError(f"unknown band {item.band!r}")
    return BASE[item.band] + min(AGE_BOOST_CAP, item.age_h / 24.0)

def _unit(seed, item_id):
    h = hashlib.sha256(f"{seed}:{item_id}".encode()).digest()
    return int.from_bytes(h[:8], "big") / 2**64

def pick(items, *, seed):
    """Return chosen item id, or None for an empty/unready pool."""
    ready = [i for i in items if i.ready]
    if not ready:
        return None
    if len({i.id for i in ready}) != len(ready):
        raise ValueError("duplicate item ids in pool")
    starved = [i for i in ready if i.age_h >= STARVE_H]
    if starved:
        return max(starved, key=lambda i: (i.age_h, -i.id)).id
    # Exploration draw: deterministic coin from the seed alone.
    top_band = max(BASE[i.band] for i in ready)
    pool = ready
    if _unit(seed, 0) < EXPLORE:
        lower = [i for i in ready if BASE[i.band] < top_band]
        if lower:
            pool = lower
    # Weighted race: smallest exponential clock wins.
    return min(pool, key=lambda i: -_ln1m(_unit(seed, i.id)) / weight(i)).id

def _ln1m(u):
    import math
    return math.log1p(-min(u, 1 - 1e-12))

def distribution(items, *, draws=4000):
    """Empirical pick share per band over seeds 0..draws-1."""
    counts = {}
    for s in range(draws):
        chosen = pick(items, seed=s)
        band = next(i.band for i in items if i.id == chosen)
        counts[band] = counts.get(band, 0) + 1
    return {k: v / draws for k, v in sorted(counts.items())}

if __name__ == "__main__":
    pool = [Item(1, "high"), Item(2, "low")]
    assert pick(pool, seed=7) in (1, 2)
    print("queue_sampling self-check ok", distribution(pool, draws=500))
