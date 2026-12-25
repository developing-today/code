#!/usr/bin/env python3
"""Guard for #23898: non-transactional CREATE INDEX CONCURRENTLY in
PostgreSQL migrations.

Production index builds must run CONCURRENTLY outside transaction
blocks, drops/reindexes of production indexes likewise, a lock_timeout
must bound the wait, and a left-behind INVALID index must have an
automatic DROP INDEX CONCURRENTLY / REINDEX INDEX CONCURRENTLY recovery.
"""

import sys


def validate(record):
    findings = []
    for stmt in record.get("statements") or []:
        kind = stmt.get("kind")
        prod = stmt.get("production", True)
        if kind in ("create_index", "drop_index", "reindex_index") and prod:
            if not stmt.get("concurrently"):
                findings.append(f"{kind} on production without CONCURRENTLY")
            if stmt.get("concurrently") and stmt.get("in_transaction"):
                findings.append(f"{kind} CONCURRENTLY inside a transaction block")
    if not record.get("lock_timeout_ms"):
        findings.append("no lock_timeout bounds the index build wait")
    if record.get("invalid_index_possible") and record.get(
        "invalid_index_recovery"
    ) not in ("drop_concurrently", "reindex_concurrently"):
        findings.append("INVALID index left behind has no concurrent recovery")
    if record.get("unique_index") and not record.get("duplicate_check_first"):
        findings.append("unique index built without prior duplicate check")
    return findings


def _good():
    return {
        "statements": [
            {
                "kind": "create_index",
                "production": True,
                "concurrently": True,
                "in_transaction": False,
            },
        ],
        "lock_timeout_ms": 5000,
        "invalid_index_possible": True,
        "invalid_index_recovery": "drop_concurrently",
        "unique_index": False,
        "duplicate_check_first": True,
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["statements"] = [
        {
            "kind": "create_index",
            "production": True,
            "concurrently": False,
            "in_transaction": True,
        }
    ]
    assert validate(bad), "blocking index build must be flagged"
    print("pg_concurrent_index_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
