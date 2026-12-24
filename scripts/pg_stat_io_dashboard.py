#!/usr/bin/env python3
"""pg_stat_io dashboard + track_io_timing gate checker (#25799).

pg_stat_io (PostgreSQL 16+) breaks I/O down by backend_type/object/context.
This module evaluates a snapshot of its rows plus pg_stat_database temp-spill
counters, derives the dashboard panels worth alerting on (context-scoped hit
ratio, normal-context eviction pressure, client-backend writes), and gates
enabling ``track_io_timing = on`` on a measured ``pg_test_timing`` overhead:
timing every read/write is only safe when the platform clock is cheap.
"""

from __future__ import annotations

CONTEXTS = ("normal", "vacuum", "bulkread", "bulkwrite")
# pg_test_timing reports ns per timing loop; above this, per-I/O timing
# measurably taxes hot paths and track_io_timing should stay off.
MAX_TIMING_OVERHEAD_NS = 50.0


def _num(row, key):
    v = row.get(key, 0)
    if isinstance(v, bool) or not isinstance(v, (int, float)) or v < 0:
        raise ValueError(f"{key} must be a non-negative number, got {v!r}")
    return float(v)


def hit_ratio(row):
    """Buffer hit ratio for one pg_stat_io row; None when no reads at all."""
    reads, hits = _num(row, "reads"), _num(row, "hits")
    if reads + hits == 0:
        return None
    return hits / (reads + hits)


def evaluate(
    rows, temp_files=0, temp_bytes=0, track_io_timing=False, pg_test_timing_ns=None
):
    """Return findings list of (severity, message) for a pg_stat_io snapshot."""
    findings = []
    if temp_files < 0 or temp_bytes < 0:
        raise ValueError("temp counters must be non-negative")
    for row in rows:
        ctx = row.get("context")
        if ctx not in CONTEXTS:
            findings.append(("error", f"unknown pg_stat_io context {ctx!r}"))
            continue
        ratio = hit_ratio(row)
        # Normal context is the shared-buffer working set; a low hit ratio
        # there means the working set does not fit, unlike bulkread/vacuum
        # which deliberately use a small ring buffer.
        if ctx == "normal" and ratio is not None and ratio < 0.90:
            findings.append(
                (
                    "warning",
                    f"normal-context hit ratio {ratio:.3f} < 0.90 "
                    f"({row.get('backend_type')}/{row.get('object')})",
                )
            )
        evictions = _num(row, "evictions")
        if ctx == "normal" and evictions > 0 and ratio is not None and ratio < 0.99:
            findings.append(
                (
                    "warning",
                    f"normal-context evictions={evictions:.0f} with "
                    f"hit ratio {ratio:.3f}: buffer churn",
                )
            )
        if (
            row.get("backend_type") == "client backend"
            and _num(row, "writes") > 0
            and _num(row, "fsyncs") == 0
            and ctx == "normal"
        ):
            findings.append(
                (
                    "info",
                    "client-backend normal writes with no fsyncs in "
                    "snapshot (checkpointer/bgwriter own durability)",
                )
            )
    if temp_bytes > 0:
        findings.append(
            (
                "warning",
                f"temp spill: {temp_files} files / {temp_bytes} bytes "
                "(work_mem too small for sorts/hashes)",
            )
        )
    # track_io_timing gate.
    if track_io_timing:
        if pg_test_timing_ns is None:
            findings.append(
                (
                    "error",
                    "track_io_timing=on without a pg_test_timing overhead measurement",
                )
            )
        elif pg_test_timing_ns > MAX_TIMING_OVERHEAD_NS:
            findings.append(
                (
                    "error",
                    f"pg_test_timing {pg_test_timing_ns}ns exceeds "
                    f"{MAX_TIMING_OVERHEAD_NS}ns budget; disable "
                    "track_io_timing",
                )
            )
        elif rows and all(
            _num(r, "read_time") == 0 and _num(r, "write_time") == 0
            for r in rows
            if _num(r, "reads") + _num(r, "writes") > 0
        ):
            findings.append(
                (
                    "warning",
                    "track_io_timing=on but all read/write times are "
                    "zero despite I/O: timing not actually recorded",
                )
            )
    elif pg_test_timing_ns is not None and pg_test_timing_ns <= MAX_TIMING_OVERHEAD_NS:
        findings.append(
            (
                "info",
                "pg_test_timing overhead within budget; track_io_timing may be enabled",
            )
        )
    return findings


def dashboard_panels():
    """The panel set the issue asks for, as (title, source) pairs."""
    return [
        ("Hit ratio by context", "pg_stat_io hits/(hits+reads)"),
        ("Normal-context evictions", "pg_stat_io evictions WHERE context='normal'"),
        (
            "Client-backend writes",
            "pg_stat_io writes WHERE backend_type='client backend'",
        ),
        ("Temp spill", "pg_stat_database temp_files/temp_bytes"),
        ("I/O time (track_io_timing)", "pg_stat_io read_time/write_time"),
    ]


def _self_check():
    rows = [
        {
            "backend_type": "client backend",
            "object": "relation",
            "context": "normal",
            "reads": 10,
            "hits": 990,
            "writes": 5,
            "evictions": 0,
            "fsyncs": 0,
            "read_time": 1.5,
            "write_time": 0.5,
        }
    ]
    assert evaluate(rows, track_io_timing=True, pg_test_timing_ns=12) == [
        (
            "info",
            "client-backend normal writes with no fsyncs in snapshot "
            "(checkpointer/bgwriter own durability)",
        )
    ]
    assert len(dashboard_panels()) == 5
    print("pg_stat_io_dashboard self-check ok")


if __name__ == "__main__":
    _self_check()
