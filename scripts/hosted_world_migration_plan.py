#!/usr/bin/env python3
"""Hosted-world many-nodes migration planner (#6285).

Moving a live world between hosts (laptop -> home server -> public host)
is a custody transfer: snapshot + checksum, read-replica catch-up within a
lag bound, quiesce, epoch-fenced cutover, rollback retained. Read replicas
never accept writes; stale-epoch nodes cannot join a multi-node session.
"""

from __future__ import annotations

HOSTS = ("laptop", "home", "public")


def plan_migration(
    source: str,
    dest: str,
    *,
    replica_lag_s: float,
    max_lag_s: float = 30.0,
    checksum_ok: bool,
    dest_attested: bool,
    backup_ok: bool,
    encrypted_transfer: bool = True,
) -> dict:
    if source not in HOSTS or dest not in HOSTS or source == dest:
        raise ValueError("migration needs two distinct known host kinds")
    blockers = []
    if not checksum_ok:
        blockers.append("snapshot_checksum_unverified")
    if replica_lag_s > max_lag_s:
        blockers.append("replica_lag_over_bound")
    if dest == "public" and not dest_attested:
        blockers.append("public_host_unattested")
    if dest == "public" and not backup_ok:
        blockers.append("no_verified_backup_before_public_cutover")
    if not encrypted_transfer:
        blockers.append("transfer_must_be_encrypted")
    steps = [
        "snapshot world and verify checksum",
        "stream to destination read replica until lag within bound",
        "quiesce writes on source",
        "final catch-up and checksum re-verify",
        "cut over custody with incremented membership epoch",
        "retain source as rollback until destination health confirmed",
    ]
    return {
        "allowed": not blockers,
        "blockers": blockers,
        "steps": steps,
        "source": source,
        "dest": dest,
    }


def replica_write_allowed(role: str) -> bool:
    return role == "primary"


def join_session(node_epoch: int, session_epoch: int, role: str = "member") -> dict:
    if node_epoch < session_epoch:
        return {"joined": False, "reason": "stale_epoch_fenced"}
    if node_epoch > session_epoch:
        return {"joined": False, "reason": "epoch_ahead_of_session"}
    return {"joined": True, "role": role, "writes": replica_write_allowed(role)}


def main() -> int:
    ok = plan_migration(
        "laptop",
        "home",
        replica_lag_s=5,
        checksum_ok=True,
        dest_attested=True,
        backup_ok=True,
    )
    assert ok["allowed"]
    assert not join_session(1, 2)["joined"]
    assert not replica_write_allowed("read_replica")
    print("hosted_world_migration_plan: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
