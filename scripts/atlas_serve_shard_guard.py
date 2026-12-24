#!/usr/bin/env python3
"""Guard core for #6666 (lane LF): atlas serve-mode sharded backend plan.

Bounded slice only: validates declared serve wiring against the acceptance
criteria. Live serve engine wiring stays with the umbrella.
"""

REPLICA_TIERS = {"internal", "public"}


def audit(plan):
    f = []
    if not plan.get("behind_config"):
        f.append("sharded backend must run behind config in the serve engine")
    if plan.get("rediscovery") not in ("periodic", "triggered", "periodic+triggered"):
        f.append(
            "re-discovery must be periodic or triggered so new shards/promotions are observed without restart"
        )
    if plan.get("restart_required_for_new_shards"):
        f.append("new shards must be observed without a restart")
    if not plan.get("snapshot_id_in_cache_key"):
        f.append(
            "ShardSet::snapshot_id() must feed the result-cache key so shard-set changes invalidate"
        )
    snap = plan.get("snapshot_id_inputs") or []
    for key in ("shard_name", "tier", "chunk_count"):
        if key not in snap:
            f.append(f"snapshot id must hash sorted {key}")
    replicas = set(plan.get("replica_tiers") or [])
    if "secret" in replicas:
        f.append("secret tier is never replicated")
    if replicas - REPLICA_TIERS:
        f.append(
            f"replicas only for internal/public, got {sorted(replicas - REPLICA_TIERS)}"
        )
    if not plan.get("standalone_shards_path"):
        f.append("standalone --shards path must keep working")
    if plan.get("standalone_via_service"):
        f.append("standalone --shards skips --via-service")
    return f


def good():
    return {
        "behind_config": True,
        "rediscovery": "periodic+triggered",
        "snapshot_id_in_cache_key": True,
        "snapshot_id_inputs": ["shard_name", "tier", "chunk_count"],
        "replica_tiers": ["internal", "public"],
        "standalone_shards_path": True,
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("atlas_serve_shard_guard self-check OK")
