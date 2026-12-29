#!/usr/bin/env python3
"""PostgreSQL FSM bloat diagnostic via pg_freespacemap (#25094).

Read-only runbook core: query templates using pg_freespace() plus a
classifier distinguishing (a) heap free-space-map staleness — FSM pages
recording space VACUUM has not refreshed, so inserts extend the relation
despite reusable space — from (b) index empty-page tracking, where btree
FSM entries describe wholly-empty pages awaiting reuse/recycling and a
large count is not heap bloat. Requires the pg_freespacemap extension
(superuser or pg_monitor to read other sessions' relations in full).
"""

from __future__ import annotations

# Read-only: SELECT only, no DDL/DML. pg_freespace(rel) returns one row per
# FSM-tracked page; avail is free bytes recorded for that page.
HEAP_FSM_SQL = """
SELECT c.relname,
       count(*)                                   AS fsm_pages,
       count(*) FILTER (WHERE f.avail = 0)        AS fsm_pages_no_space,
       sum(f.avail)                               AS recorded_free_bytes,
       pg_relation_size(c.oid)                    AS heap_bytes,
       pg_relation_size(c.oid, 'fsm')             AS fsm_bytes
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
CROSS JOIN LATERAL pg_freespace(c.oid) AS f(blkno, avail)
WHERE c.relkind IN ('r', 'm') AND n.nspname = %(schema)s
GROUP BY c.relname, c.oid
ORDER BY fsm_bytes DESC;
""".strip()

INDEX_FSM_SQL = """
SELECT c.relname AS index_name, i.indrelid::regclass AS table_name,
       count(*) AS fsm_pages,
       count(*) FILTER (WHERE f.avail > 0) AS empty_pages_tracked
FROM pg_class c
JOIN pg_index i ON i.indexrelid = c.oid
CROSS JOIN LATERAL pg_freespace(c.oid) AS f(blkno, avail)
WHERE c.relkind = 'i'
GROUP BY c.relname, i.indrelid
ORDER BY empty_pages_tracked DESC;
""".strip()

REQUIREMENTS = (
    "CREATE EXTENSION pg_freespacemap (superuser); "
    "queries are read-only SELECTs; pg_monitor/superuser for full visibility"
)


def classify_heap(
    relname: str,
    heap_bytes: int,
    fsm_bytes: int,
    fsm_pages: int,
    fsm_pages_no_space: int,
    recorded_free_bytes: int,
) -> dict:
    """FSM bloat vs normal: the _fsm fork itself should stay ~1/256 of heap
    (one FSM page per 256 heap pages at 8kB blocks, plus tree levels)."""
    if heap_bytes <= 0:
        return {"relation": relname, "verdict": "empty", "action": "none"}
    fsm_ratio = fsm_bytes / heap_bytes
    free_ratio = recorded_free_bytes / heap_bytes
    stale_share = (fsm_pages_no_space / fsm_pages) if fsm_pages else 0.0
    if fsm_ratio > 0.05:
        verdict, action = (
            "fsm-bloat",
            "VACUUM (not FULL) to rebuild FSM; if _fsm stays oversized "
            "after the heap shrank, VACUUM FULL / pg_repack in a window",
        )
    elif free_ratio > 0.20 and stale_share > 0.5:
        verdict, action = (
            "stale-fsm",
            "recorded free space is not being reused: run VACUUM to "
            "refresh the FSM before inserts extend the relation",
        )
    elif free_ratio > 0.20:
        verdict, action = (
            "normal-free-space",
            "reusable space tracked correctly; no action, "
            "autovacuum will keep it current",
        )
    else:
        verdict, action = "healthy", "none"
    return {
        "relation": relname,
        "verdict": verdict,
        "action": action,
        "fsm_ratio": round(fsm_ratio, 4),
        "free_ratio": round(free_ratio, 4),
    }


def classify_index(index_name: str, empty_pages_tracked: int, index_pages: int) -> dict:
    """Index FSM tracks empty pages for reuse; that is not heap FSM bloat."""
    share = (empty_pages_tracked / index_pages) if index_pages else 0.0
    if share > 0.30:
        verdict, action = (
            "index-empty-pages",
            "many recycled empty pages: REINDEX CONCURRENTLY if the "
            "index is also bloated; VACUUM alone will not shrink it",
        )
    else:
        verdict, action = "healthy", "none (empty-page tracking is normal)"
    return {
        "index": index_name,
        "verdict": verdict,
        "action": action,
        "empty_share": round(share, 4),
    }


def assert_read_only(sql: str) -> None:
    body = " ".join(sql.split()).upper()
    for verb in (
        "INSERT",
        "UPDATE",
        "DELETE",
        "DROP",
        "ALTER",
        "CREATE",
        "VACUUM",
        "REINDEX",
        "TRUNCATE",
    ):
        if f" {verb} " in f" {body} " or body.startswith(verb):
            raise ValueError(f"diagnostic SQL must be read-only, found {verb}")


def _self_check() -> None:
    assert_read_only(HEAP_FSM_SQL)
    assert_read_only(INDEX_FSM_SQL)
    assert (
        classify_heap("t", 100_000_000, 20_000_000, 1000, 900, 0)["verdict"]
        == "fsm-bloat"
    )
    assert (
        classify_heap("t", 100_000_000, 400_000, 1000, 900, 30_000_000)["verdict"]
        == "stale-fsm"
    )
    assert (
        classify_heap("t", 100_000_000, 400_000, 1000, 100, 30_000_000)["verdict"]
        == "normal-free-space"
    )
    assert classify_index("i", 400, 1000)["verdict"] == "index-empty-pages"
    print("pg_fsm_bloat self-check ok")


if __name__ == "__main__":
    _self_check()
