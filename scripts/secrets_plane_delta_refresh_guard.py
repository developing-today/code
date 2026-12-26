#!/usr/bin/env python3
"""#13948 secrets plane — delta refresh / broker peer sync / dual-store put angle (lane NC, 2026-12-24)."""


def validate(r):
    f = []
    if r.get("refresh") not in ("delta", "full-declared"):
        f.append("refresh mode undeclared")
    if r.get("refresh") == "delta" and r.get("since_version") is None:
        f.append("delta refresh without since_version")
    if (
        r.get("applied_version") is not None
        and r.get("since_version") is not None
        and r["applied_version"] <= r["since_version"]
    ):
        f.append("applied version not advancing")
    if r.get("peer_sync") and not r.get("peer_authenticated"):
        f.append("broker peer sync unauthenticated")
    if r.get("put_stores") is None or r["put_stores"] < 2:
        f.append("dual-store put requires both stores")
    if r.get("put_partial") and not r.get("put_reconciled"):
        f.append("partial dual-store put unreconciled")
    if r.get("secret_value_logged"):
        f.append("secret value must never be logged (names only)")
    if not r.get("secret_name"):
        f.append("missing secret name")
    if r.get("stale_read") and not r.get("staleness_named"):
        f.append("stale secret read unnamed")
    if r.get("revoked") and r.get("action") == "serve":
        f.append("revoked secret must not be served")
    return f


GOOD = dict(
    refresh="delta",
    since_version=7,
    applied_version=9,
    peer_sync=True,
    peer_authenticated=True,
    put_stores=2,
    put_partial=False,
    put_reconciled=True,
    secret_value_logged=False,
    secret_name="EXAMPLE_TOKEN",
    stale_read=False,
    staleness_named=True,
    revoked=False,
    action="serve",
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
