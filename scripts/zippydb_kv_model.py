#!/usr/bin/env python3
"""ZippyDB/Shard-Manager verification model (#27481).

Executable specification, not production code: primary-lease reads,
Paxos quorum fallback, epoch fencing, mu-shard atomic batches.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class Replica:
    name: str
    version: int
    value: str | None


def read(replicas, *, primary, lease_valid, quorum):
    """Valid lease -> primary read. Expired lease -> quorum read.

    Quorum must be a strict majority of replicas; the highest
    version among respondents wins (Paxos read-your-writes floor).
    """
    if quorum * 2 <= len(replicas):
        raise ValueError("quorum must be a strict majority")
    by_name = {r.name: r for r in replicas}
    if primary not in by_name:
        raise ValueError("primary not in replica set")
    if lease_valid:
        r = by_name[primary]
        return {"source": "primary-lease", "version": r.version, "value": r.value}
    respondents = sorted(replicas, key=lambda r: r.version, reverse=True)[:quorum]
    best = respondents[0]
    return {
        "source": "paxos-quorum",
        "version": best.version,
        "value": best.value,
        "respondents": [r.name for r in respondents],
    }


def write_allowed(*, write_epoch, current_epoch, lease_valid):
    """Shard Manager fencing: stale epochs never write, lease or not."""
    if write_epoch < current_epoch:
        return False, "stale-epoch fenced"
    if write_epoch > current_epoch:
        return False, "future epoch not yet installed"
    if not lease_valid:
        return False, "primary lease expired"
    return True, "ok"


def mu_shard_batch(keys, *, prefix, p_shards, epoch, current_epoch):
    """Atomic prefix batch across p-shard splits: all-or-none.

    Every key must carry the mu-shard prefix and map to a known
    p-shard; any violation rejects the whole batch (no partials),
    including after a split remaps keys to new p-shards.
    """
    if epoch != current_epoch:
        return {"applied": False, "reason": "stale-epoch fenced", "keys": []}
    if not keys:
        return {"applied": False, "reason": "empty batch", "keys": []}
    for k in keys:
        if not k.startswith(prefix):
            return {
                "applied": False,
                "reason": f"key outside mu-shard prefix: {k}",
                "keys": [],
            }
        if k not in p_shards:
            return {
                "applied": False,
                "reason": f"key unmapped after split: {k}",
                "keys": [],
            }
    return {
        "applied": True,
        "reason": "ok",
        "keys": list(keys),
        "p_shards": sorted({p_shards[k] for k in keys}),
    }
