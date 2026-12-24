#!/usr/bin/env python3
"""PostgreSQL index-only-scan heap_fetches / VM coverage tuning (#24850).

An index-only scan only stays index-only when the visibility map (VM) marks
pages all-visible; EXPLAIN (ANALYZE, BUFFERS) reports the spill as
"Heap Fetches: N". Track that ratio per covering-index query, tighten
per-table autovacuum on write-heavy IOS tables so VM bits are restored
promptly, and VACUUM (ANALYZE) after bulk ETL loads (which leave VM bits
clear) before the read workload pays heap fetches.
"""

from __future__ import annotations

import re

_HEAP_FETCHES = re.compile(r"Heap Fetches:\s*(\d+)")
_ROWS = re.compile(r"rows=(\d+)(?:\.\.\d+)?\s+loops=(\d+)")


def parse_explain(text: str) -> dict:
    """Extract heap fetches + rows from EXPLAIN (ANALYZE, BUFFERS) output."""
    fetches = [int(m) for m in _HEAP_FETCHES.findall(text)]
    if not fetches:
        raise ValueError(
            "no 'Heap Fetches:' line — not an index-only scan plan, "
            "or ANALYZE was not enabled"
        )
    rows = sum(int(r) * int(loops) for r, loops in _ROWS.findall(text))
    total = sum(fetches)
    return {
        "heap_fetches": total,
        "rows": rows,
        "fetch_ratio": round(total / rows, 4) if rows else None,
        "index_only": "Index Only Scan" in text,
    }


def assess(table: str, heap_fetches: int, rows: int, write_heavy: bool = False) -> dict:
    if rows <= 0:
        return {"table": table, "verdict": "no-rows", "action": "none"}
    ratio = heap_fetches / rows
    if ratio < 0.01:
        verdict, action = "healthy", "VM coverage good; keep monitoring heap_fetches"
    elif ratio < 0.10:
        verdict = "vm-gaps"
        action = (
            "schedule VACUUM (ANALYZE); check autovacuum is keeping up "
            "with update/delete churn on this table"
        )
    else:
        verdict = "vm-poor"
        action = (
            "VACUUM (ANALYZE) now to restore all-visible bits; then tighten "
            "per-table autovacuum (below) if the table is write-heavy"
        )
    out = {
        "table": table,
        "verdict": verdict,
        "action": action,
        "fetch_ratio": round(ratio, 4),
    }
    if write_heavy and ratio >= 0.01:
        out["autovacuum"] = recommend_autovacuum(table)
    return out


def recommend_autovacuum(table: str, live_tuples: int = 1_000_000) -> dict:
    """Per-table settings: vacuum earlier (small scale factor) but throttle
    cost so foreground IOS latency is not hurt. Defaults (0.2 scale, 2ms
    delay) let 20% of a large table go VM-stale before vacuuming."""
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.]*", table):
        raise ValueError(f"unsafe table name: {table!r}")
    scale = 0.02 if live_tuples >= 1_000_000 else 0.05
    return {
        "autovacuum_vacuum_scale_factor": scale,
        "autovacuum_vacuum_cost_delay": "5ms",
        "autovacuum_vacuum_cost_limit": 1000,
        "sql": (
            f"ALTER TABLE {table} SET (autovacuum_vacuum_scale_factor = {scale}, "
            f"autovacuum_vacuum_cost_delay = '5ms', "
            f"autovacuum_vacuum_cost_limit = 1000);"
        ),
        "reasoning": (
            "vacuum at 2-5% dead tuples restores VM all-visible bits "
            "before heap_fetches climb; cost delay/limit bounds I/O impact"
        ),
    }


def post_etl_step(table: str, rows_loaded: int) -> dict:
    """Bulk loads leave VM bits clear: vacuum before reads resume."""
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.]*", table):
        raise ValueError(f"unsafe table name: {table!r}")
    needed = rows_loaded >= 10_000
    return {
        "table": table,
        "vacuum_analyze": needed,
        "sql": f"VACUUM (ANALYZE) {table};" if needed else None,
        "reason": (
            "bulk load >=10k rows: VM bits unset, index-only scans would "
            "heap-fetch until vacuum sets all-visible"
            if needed
            else "small load: autovacuum will cover it"
        ),
    }


def _self_check() -> None:
    plan = (
        "Index Only Scan using idx on t  (cost=0.42..8.44 rows=100 loops=1)\n"
        "  Heap Fetches: 40\n"
    )
    parsed = parse_explain(plan)
    assert parsed["heap_fetches"] == 40 and parsed["fetch_ratio"] == 0.4, parsed
    assert assess("t", 40, 100, write_heavy=True)["verdict"] == "vm-poor"
    assert assess("t", 0, 100)["verdict"] == "healthy"
    assert post_etl_step("t", 50_000)["vacuum_analyze"] is True
    print("pg_ios_heap_fetches self-check ok")


if __name__ == "__main__":
    _self_check()
