#!/usr/bin/env python3
"""#9093 backup mesh — restore-proof / retention angle (lane NC, 2026-12-24)."""


def validate(r):
    f = []
    if r.get("retention_days") is None or r["retention_days"] < 14:
        f.append("retention below 14d floor")
    if not r.get("encrypted"):
        f.append("backup must be encrypted (restic-zstd)")
    if r.get("legs") is None or r["legs"] < 2:
        f.append("mesh needs at least two legs (R2/laptop/Drive)")
    if r.get("restore_proof_age_days") is None or r["restore_proof_age_days"] > r.get(
        "restore_proof_bound_days", 30
    ):
        f.append("restore proof stale or missing")
    if r.get("restore_verified") is not True:
        f.append("restore not verified")
    if r.get("snapshot_age_h") is None or r["snapshot_age_h"] > r.get(
        "snapshot_bound_h", 26
    ):
        f.append("snapshot stale beyond bound")
    if r.get("d1_included") is not True or r.get("laptop_db_included") is not True:
        f.append("D1 and laptop DBs must be in the mesh")
    if r.get("prune_without_proof"):
        f.append("prune before restore proof refused")
    if r.get("secret_in_backup_manifest"):
        f.append("secret material in backup manifest")
    return f


GOOD = dict(
    retention_days=14,
    encrypted=True,
    legs=3,
    restore_proof_age_days=5,
    restore_proof_bound_days=30,
    restore_verified=True,
    snapshot_age_h=10,
    snapshot_bound_h=26,
    d1_included=True,
    laptop_db_included=True,
    prune_without_proof=False,
    secret_in_backup_manifest=False,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
