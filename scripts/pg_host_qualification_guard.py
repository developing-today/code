#!/usr/bin/env python3
"""Guard PostgreSQL host qualification evidence (#26938).

A host is not qualified for PostgreSQL until pg_test_fsync shows the
storage honours fsync at a usable rate for the configured
wal_sync_method, and pg_test_timing shows clock overhead low enough
that timing-based decisions (and EXPLAIN ANALYZE) are trustworthy.
Single short runs, tmpfs data directories, and comparing methods the
server will not use all produce numbers that look fine and mean
nothing.
"""

import sys

MIN_FSYNC_OPS = 100  # below this, commit latency dominates
MAX_TIMING_NS = 1000  # per clock call; above, timing is noise
MIN_RUN_SECONDS = 10
MIN_REPEATS = 2


def audit(ev):
    f = []
    if ev.get("data_dir_filesystem") in ("tmpfs", "ramfs"):
        f.append(
            "ERROR: data directory on tmpfs/ramfs: fsync numbers do not qualify real storage"
        )
    fsync = ev.get("pg_test_fsync", {})
    if not fsync:
        f.append("ERROR: no pg_test_fsync evidence")
    else:
        method = ev.get("wal_sync_method")
        if method and method not in fsync:
            f.append(
                f"ERROR: pg_test_fsync did not measure configured wal_sync_method={method}"
            )
        for name, ops in fsync.items():
            if not isinstance(ops, (int, float)) or ops <= 0:
                f.append(f"ERROR: pg_test_fsync {name} ops/sec not positive: {ops!r}")
            elif name == method and ops < MIN_FSYNC_OPS:
                f.append(
                    f"ERROR: {name} at {ops} ops/sec below qualification floor {MIN_FSYNC_OPS}"
                )
        if (
            fsync.get("open_datasync")
            and fsync.get("fsync")
            and fsync["open_datasync"] > 10 * fsync["fsync"]
        ):
            f.append(
                "WARN: open_datasync implausibly faster than fsync; storage may be lying about durability"
            )
    timing = ev.get("pg_test_timing_ns")
    if timing is None:
        f.append("ERROR: no pg_test_timing evidence")
    elif timing > MAX_TIMING_NS:
        f.append(
            f"ERROR: pg_test_timing {timing} ns/call above {MAX_TIMING_NS} ns ceiling"
        )
    if ev.get("run_seconds", 0) < MIN_RUN_SECONDS:
        f.append(
            f"ERROR: qualification run {ev.get('run_seconds')}s shorter than {MIN_RUN_SECONDS}s minimum"
        )
    if ev.get("repeats", 0) < MIN_REPEATS:
        f.append(
            f"WARN: only {ev.get('repeats', 0)} repeat(s); qualify on at least {MIN_REPEATS} runs"
        )
    if ev.get("concurrent_load"):
        f.append(
            "WARN: measured under concurrent load; numbers are not a clean host baseline"
        )
    if not ev.get("host_id") or not ev.get("measured_at"):
        f.append(
            "ERROR: evidence lacks host_id/measured_at; cannot bind result to a host or date"
        )
    return f


def _self_check():
    good = {
        "data_dir_filesystem": "ext4",
        "wal_sync_method": "fdatasync",
        "pg_test_fsync": {"fdatasync": 4200, "fsync": 3900},
        "pg_test_timing_ns": 42,
        "run_seconds": 30,
        "repeats": 3,
        "host_id": "amd-6",
        "measured_at": "2026-12-24",
    }
    assert audit(good) == [], audit(good)
    assert any("tmpfs" in x for x in audit({**good, "data_dir_filesystem": "tmpfs"}))
    print("pg_host_qualification_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(__doc__)
