#!/usr/bin/env python3
"""Guard core for #5755 (lane LF): atlas shard fan-out plan audit.

Bounded slice only: validates a declared fan-out plan against the issue's
invariants. Live Turso wiring stays with the umbrella.
"""

TIERS = {"public", "internal", "secret"}


def audit(plan):
    f = []
    shards = plan.get("shards") or []
    if not shards:
        f.append("shard set must be discovered from a registry, not empty/hardcoded")
    names = [s.get("name") for s in shards]
    if len(names) != len(set(names)):
        f.append("duplicate shard names")
    for s in shards:
        if s.get("tier") not in TIERS:
            f.append(f"shard {s.get('name')} has unknown tier {s.get('tier')}")
        if not isinstance(s.get("chunks"), int) or s["chunks"] < 0:
            f.append(f"shard {s.get('name')} missing chunk count for snapshot id")
    tiers = {s.get("tier") for s in shards}
    if "secret" in tiers and not plan.get("secret_token_explicit"):
        f.append(
            "secret tier is never in a default fan-out; explicit secret-capable token required"
        )
    if plan.get("discovery") not in ("registry", "manifest-fanout"):
        f.append(
            "shard discovery must resolve from registry or manifest fan-out so new shards join without code changes"
        )
    if not plan.get("parallel"):
        f.append("fan-out must query shards in parallel")
    if plan.get("merge") != "distance":
        f.append("per-shard top-k must merge by distance")
    if plan.get("metric") not in ("cosine", "dot", "l2", "jaccard"):
        f.append("metric must be declared (cosine for this corpus)")
    if plan.get("scoped_topic") and not plan.get("scoped_shards_only"):
        f.append("scoped query must touch only that topic's shards")
    if plan.get("expand") and plan.get("expand_tier") not in tiers:
        f.append("--expand hydration must come from the caller's tier content store")
    snap = plan.get("snapshot_id_inputs") or []
    if "shard_set" not in snap or "per_shard_counts" not in snap:
        f.append(
            "result-cache snapshot id must incorporate shard set + per-shard counts"
        )
    if not plan.get("fts_answer"):
        f.append(
            "keyword/FTS answer must be declared (shards have no chunks_fts in MVCC mode)"
        )
    if plan.get("secret_replicated"):
        f.append("secret tier is never replicated")
    return f


def good():
    return {
        "shards": [
            {"name": "atlas-core-internal-code-00", "tier": "internal", "chunks": 3500},
            {"name": "atlas-core-internal-docs-00", "tier": "internal", "chunks": 4200},
        ],
        "discovery": "registry",
        "parallel": True,
        "merge": "distance",
        "metric": "cosine",
        "expand": True,
        "expand_tier": "internal",
        "snapshot_id_inputs": ["shard_set", "per_shard_counts"],
        "fts_answer": "libsql-monolith-until-cutover",
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("atlas_shard_fanout_guard self-check OK")
