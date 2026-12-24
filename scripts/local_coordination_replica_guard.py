#!/usr/bin/env python3
"""Local coordination replica for database-down resilience (#8583). Bounded guard slice, Lane KW."""


def audit(r):
    f = []
    if r.get("db_down") and not r.get("replica_available"):
        f.append("database down and no local replica")
    if r.get("replica_available") and r.get("replica_age_s", 0) > 300:
        f.append("replica stale >300s")
    if r.get("writes_queued_offline") and not r.get("idempotency_keys"):
        f.append("offline writes without idempotency keys")
    if r.get("replay_done") and r.get("conflicts_unresolved"):
        f.append("replay done with unresolved conflicts")
    if r.get("replica_available") and not r.get("checksum_verified"):
        f.append("replica checksum unverified")
    if r.get("claims_made_offline") and not r.get("fencing_token"):
        f.append("offline claims without fencing token")
    if r.get("db_down") and r.get("destructive_ops_allowed"):
        f.append("destructive ops allowed while database down")
    if r.get("replica_available") and r.get("schema_version") != r.get(
        "db_schema_version"
    ):
        f.append("replica schema version mismatch")
    return f


def self_check():
    ok = {
        "db_down": True,
        "replica_available": True,
        "replica_age_s": 10,
        "checksum_verified": True,
        "schema_version": 3,
        "db_schema_version": 3,
    }
    assert audit(ok) == []
    assert any("no local replica" in x for x in audit({"db_down": True}))
    assert any("stale" in x for x in audit(dict(ok, replica_age_s=301)))
    assert any("idempotency" in x for x in audit(dict(ok, writes_queued_offline=True)))
    assert any(
        "unresolved conflicts" in x
        for x in audit(dict(ok, replay_done=True, conflicts_unresolved=1))
    )
    assert any("checksum" in x for x in audit(dict(ok, checksum_verified=False)))
    assert any("fencing" in x for x in audit(dict(ok, claims_made_offline=True)))
    assert any(
        "destructive" in x for x in audit(dict(ok, destructive_ops_allowed=True))
    )
    return True


if __name__ == "__main__":
    self_check()
    print("local_coordination_replica_guard self-check OK")
