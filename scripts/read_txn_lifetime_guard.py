#!/usr/bin/env python3
"""Guard for #22869: bound read-transaction lifetimes in embedded
SQLite WAL and CoW B-tree (redb/LMDB) query handlers so checkpointing
and page reclamation stay bounded under concurrent UI/sync activity."""

from __future__ import annotations

KNOWN_STORES = {"sqlite-wal", "redb", "lmdb"}


def check_handlers(handlers: list[dict]) -> list[str]:
    findings: list[str] = []
    seen: set = set()
    for h in handlers:
        name = h.get("name")
        if name in seen:
            findings.append(f"duplicate handler {name!r}")
        seen.add(name)
        if h.get("store") not in KNOWN_STORES:
            findings.append(f"handler {name!r} store unknown or unclassified")
        bound = h.get("max_read_txn_s")
        if not isinstance(bound, (int, float)) or bound <= 0:
            findings.append(f"handler {name!r} read-transaction bound missing")
            bound = None
        age = h.get("oldest_snapshot_age_s")
        if age is None:
            findings.append(f"handler {name!r} oldest snapshot age unknown")
        elif bound is not None and age > bound:
            findings.append(
                f"handler {name!r} snapshot age {age}s exceeds bound {bound}s"
            )
        if not h.get("checkpoint_or_reclaim_bounded"):
            findings.append(
                f"handler {name!r} checkpoint/reclamation not proven bounded"
            )
        if h.get("holds_snapshot_across_await"):
            findings.append(
                f"handler {name!r} holds read snapshot across an await point"
            )
    return findings


def _self_check() -> None:
    good = [
        {
            "name": "ui",
            "store": "sqlite-wal",
            "max_read_txn_s": 5,
            "oldest_snapshot_age_s": 1,
            "checkpoint_or_reclaim_bounded": True,
        }
    ]
    assert check_handlers(good) == [], check_handlers(good)
    bad = [dict(good[0], oldest_snapshot_age_s=99)]
    assert check_handlers(bad), "over-bound snapshot must be flagged"


if __name__ == "__main__":
    _self_check()
    print("read_txn_lifetime_guard self-check ok")
