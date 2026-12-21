#!/usr/bin/env python3
"""Super E2E Wave 2 SQLite scale, 16-shard routing, child peak RSS (VmHWM + wait4),
EXPLAIN QUERY PLAN audit, and latency percentile harness (pure Python 3 stdlib).

Strict #3352 argument contract — parsed completely before any subprocess, file,
disk, or SQLite I/O:
    python3 pkgs/id/scripts/graph/super_e2e_scale_latency.py --selftest [--json]
    python3 pkgs/id/scripts/graph/super_e2e_scale_latency.py \
        [--tiers 10000,100000] \
        [--latency-iters 500] \
        [--shards 16] \
        [--seed 20261218] \
        [--max-rss-mib N] \
        [--allow-100ms-issue <#N|https://github.com/developing-today/code/issues/N>] \
        [--json]

Exit codes:
    0  All checks and SLA/RSS thresholds passed.
    1  Measurement failed an assertion, index-plan check, RSS cap, or >=100ms gate.
    2  Invalid CLI usage (unknown flag, duplicate flag, duplicate tier, leading/trailing
       whitespace, positional arg, bad value, disallowed flag combination) or insufficient
       free disk space.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import random
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

_ISSUE_URL_PREFIX = "https://github.com/developing-today/code/issues/"
_MAX_SAFE_INT = (1 << 53) - 1
_MIN_FREE_DISK_BYTES = 512 * 1024 * 1024
_DEFAULT_TIERS = (10_000, 100_000)
_DEFAULT_LATENCY_ITERS = 500
_DEFAULT_SHARDS = 16
_DEFAULT_SEED = 20261218
_MAX_STDERR_BYTES = 1024 * 1024
_VM_HWM_LINE_RE = re.compile(r"VmHWM:[ \t]+[1-9][0-9]* kB", re.ASCII)
_DISALLOWED_PLAN_STEP_RE = re.compile(
    r"\b(?:USE|USING)(?:[\s\xa0]+)TEMP(?:[\s\xa0]+)B[\s\xa0-]*TREE\b"
    r"|\bTEMP(?:[\s\xa0]+)B[\s\xa0-]*TREE\b"
    r"|\bTEMPORARY(?:[\s\xa0]+)B[\s\xa0-]*TREE\b"
    r"|\bUSING(?:[\s\xa0]+)TEMPORARY(?:[\s\xa0]+)TABLE\b"
    r"|\bBLOOM(?:[\s\xa0]+)FILTER\b"
    r"|\bCO-ROUTINE\b"
    r"|\bMATERIALIZED?\b"
    r"|\bSCAN\b",
    re.IGNORECASE | re.ASCII,
)
_VIRTUAL_TABLE_INDEX_FULL_RE = re.compile(
    r"SCAN ([A-Za-z0-9_]+) VIRTUAL TABLE INDEX [0-9]+:[A-Za-z0-9_]+", re.ASCII
)
_SEARCH_WORD_RE = re.compile(r"\bSEARCH\b", re.IGNORECASE | re.ASCII)
_AUTOMATIC_WORD_RE = re.compile(r"\bAUTOMATIC\b", re.IGNORECASE | re.ASCII)
_INDEXED_SEARCH_RE = re.compile(
    r"SEARCH [A-Za-z0-9_]+ USING (?:COVERING )?INDEX [A-Za-z0-9_]+ \(",
    re.ASCII,
)
_UNSET = object()


def is_positive_ascii_int_str(raw: str) -> bool:
    """Return True only for canonical positive ASCII decimal strings (no whitespace/leading zero)."""
    return bool(raw) and raw.isascii() and raw.isdigit() and not raw.startswith("0")


def is_valid_issue_ref(raw: str) -> bool:
    """Strictly validate `#N` or canonical developing-today/code issue URL without trimming."""
    if raw.startswith("#"):
        rest = raw[1:]
        return is_positive_ascii_int_str(rest) and int(rest, 10) <= (1 << 64) - 1
    if raw.startswith(_ISSUE_URL_PREFIX):
        rest = raw[len(_ISSUE_URL_PREFIX) :]
        return is_positive_ascii_int_str(rest) and int(rest, 10) <= (1 << 64) - 1
    return False


def percentile_us(samples_us: list[float], pct: int) -> float:
    if not samples_us:
        raise ValueError("samples_us cannot be empty")
    if pct < 1 or pct > 100:
        raise ValueError(f"percentile out of range: {pct}")
    ordered = sorted(samples_us)
    idx = max(0, ((len(ordered) * pct + 99) // 100) - 1)
    return round(ordered[idx], 2)


def summarize_samples(
    samples_us: list[float],
    *,
    nonempty_hits: int | None = None,
    total_rows_returned: int | None = None,
) -> dict[str, float | int]:
    summary: dict[str, float | int] = {
        "n": len(samples_us),
        "p50_us": percentile_us(samples_us, 50),
        "p95_us": percentile_us(samples_us, 95),
        "p99_us": percentile_us(samples_us, 99),
    }
    if nonempty_hits is not None:
        summary["nonempty_hits"] = nonempty_hits
    if total_rows_returned is not None:
        summary["total_rows_returned"] = total_rows_returned
    return summary


def parse_proc_status_vm_hwm_kib(status_text: str) -> int:
    """Strictly parse `VmHWM:<ws><positive-int-no-leading-zero> kB` from Linux /proc/<pid>/status."""
    found: int | None = None
    for line in status_text.split("\n"):
        if line.startswith("VmHWM:"):
            if found is not None:
                raise ValueError("duplicate VmHWM line in /proc status")
            if _VM_HWM_LINE_RE.fullmatch(line) is None:
                raise ValueError(f"malformed VmHWM line: {line!r}")
            num_s = line[len("VmHWM:") :].split()[-2]
            val = int(num_s, 10)
            if val <= 0:
                raise ValueError(f"VmHWM must be > 0 KiB, got {val}")
            found = val
    if found is None:
        raise ValueError("missing VmHWM: line in /proc status")
    return found


def read_child_vm_hwm_kib(pid: int) -> int:
    """Read authoritative post-exec VmHWM KiB for a non-self child PID (never /proc/self/statm)."""
    if isinstance(pid, bool) or not isinstance(pid, int) or pid <= 0:
        raise ValueError(f"invalid child pid: {pid!r}")
    if pid == os.getpid():
        raise ValueError(f"refusing self-PID RSS measurement (pid={pid})")
    status_path = Path(f"/proc/{pid}/status")
    text = status_path.read_text(encoding="utf-8")
    return parse_proc_status_vm_hwm_kib(text)


def shard_for_subject(subject: str, shard_count: int) -> int:
    digest = hashlib.blake2b(subject.encode("utf-8"), digest_size=4).digest()
    return int.from_bytes(digest, "big") % shard_count


def _has_valid_indexed_search(detail: str) -> bool:
    """Validate a single-line indexed SEARCH step with mandatory balanced constraint parens."""
    if not all(0x20 <= ord(ch) <= 0x7E for ch in detail):
        return False
    if _DISALLOWED_PLAN_STEP_RE.search(detail):
        return False
    if len(_SEARCH_WORD_RE.findall(detail)) != 1:
        return False
    if _AUTOMATIC_WORD_RE.search(detail):
        return False
    m = _INDEXED_SEARCH_RE.match(detail)
    if m is None:
        return False
    open_idx = m.end() - 1
    depth = 0
    close_idx = -1
    for idx in range(open_idx, len(detail)):
        ch = detail[idx]
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                close_idx = idx
                break
            if depth < 0:
                return False
    if close_idx == -1 or depth != 0:
        return False
    if not detail[open_idx + 1 : close_idx].strip():
        return False
    return detail[close_idx + 1 :] in ("", " LEFT-JOIN")


def audit_explain_plan_details(
    details: list[str],
    label: str,
    *,
    allow_virtual_table_index: bool = False,
    verified_virtual_tables: frozenset[str] | None = None,
) -> list[str]:
    """Validate every EXPLAIN QUERY PLAN detail row independently.

    Rejects empty plans, any case-insensitive `SCAN`, `USE/USING TEMP B-TREE`,
    `TEMP/TEMPORARY B-TREE`, `USING TEMPORARY TABLE`, `BLOOM FILTER`, `CO-ROUTINE`,
    `MATERIALIZE`, or `MATERIALIZED` row (except an exact ASCII FTS-style
    `SCAN <tbl> VIRTUAL TABLE INDEX <n>:<idx>` fullmatch when
    `allow_virtual_table_index=True`, further restricted to `verified_virtual_tables`
    when provided by `audit_explain_plan`), any bare/automatic/unindexed/malformed
    `SEARCH` row, and plans lacking any validated index-backed access step.
    """
    if not details:
        raise AssertionError(f"{label} returned empty EXPLAIN QUERY PLAN")
    has_index = False
    for detail in details:
        if not all(0x20 <= ord(ch) <= 0x7E for ch in detail):
            raise AssertionError(
                f"{label} used non-ASCII or control characters in plan step: {detail!r}"
            )
        if _DISALLOWED_PLAN_STEP_RE.search(detail):
            m = (
                _VIRTUAL_TABLE_INDEX_FULL_RE.fullmatch(detail)
                if allow_virtual_table_index
                else None
            )
            if m is not None and (
                verified_virtual_tables is None or m.group(1) in verified_virtual_tables
            ):
                has_index = True
                continue
            raise AssertionError(f"{label} used disallowed plan step: {detail}")
        if _SEARCH_WORD_RE.search(detail):
            if not _has_valid_indexed_search(detail):
                raise AssertionError(
                    f"{label} used unindexed or automatic SEARCH step: {detail}"
                )
            has_index = True
    if not has_index:
        raise AssertionError(f"{label} missing expected index usage: {' | '.join(details)}")
    return details


def audit_explain_plan(
    conn: sqlite3.Connection,
    sql: str,
    params: tuple,
    label: str,
    *,
    allow_virtual_table_index: bool = False,
) -> list[str]:
    rows = conn.execute(f"EXPLAIN QUERY PLAN {sql}", params).fetchall()
    details = [str(r[3]) for r in rows]
    verified_virtual_tables: frozenset[str] | None = None
    n_vscan = 0
    if allow_virtual_table_index:
        vtables: set[str] = set()
        for detail in details:
            m = _VIRTUAL_TABLE_INDEX_FULL_RE.fullmatch(detail)
            if m is not None:
                n_vscan += 1
                tbl = m.group(1)
                row = conn.execute(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ? COLLATE NOCASE",
                    (tbl,),
                ).fetchone()
                if row is not None and str(row[0] or "").upper().startswith(
                    "CREATE VIRTUAL TABLE "
                ):
                    vtables.add(tbl)
        verified_virtual_tables = frozenset(vtables)
    audited = audit_explain_plan_details(
        details,
        label,
        allow_virtual_table_index=allow_virtual_table_index,
        verified_virtual_tables=verified_virtual_tables,
    )
    if allow_virtual_table_index and n_vscan > 0:
        explain_rows = conn.execute(f"EXPLAIN {sql}", params).fetchall()
        opcodes = [str(r[1]) for r in explain_rows]
        vopen_count = opcodes.count("VOpen")
        vfilter_count = opcodes.count("VFilter")
        if (
            vopen_count < n_vscan
            or vfilter_count < n_vscan
            or "Rewind" in opcodes
            or "Next" in opcodes
        ):
            raise AssertionError(
                f"{label} failed EXPLAIN virtual-table bytecode verification: "
                f"n_vscan={n_vscan} VOpen={vopen_count} VFilter={vfilter_count} "
                f"has_rewind={'Rewind' in opcodes} has_next={'Next' in opcodes}"
            )
    return audited


def _db_bytes(base: Path) -> int:
    total = 0
    for suffix in ("", "-wal", "-shm"):
        p = Path(f"{base}{suffix}")
        if p.exists():
            total += p.stat().st_size
    return total


def _link_target_index(i: int, n_rows: int) -> int:
    """Link each `i % 4 == 2` row to the next `idx % 4 == 2` row so 2-hop chains always exist."""
    nxt = i + 4
    return nxt if nxt < n_rows else 2


def _run_scale_tier(tmpdir: Path, n_rows: int, iters: int, rng: random.Random) -> dict:
    db_path = tmpdir / f"tier_{n_rows}.sqlite3"
    conn = sqlite3.connect(str(db_path))
    try:
        conn.execute("PRAGMA journal_mode=WAL")
        conn.execute("PRAGMA synchronous=NORMAL")
        conn.execute(
            "CREATE TABLE triples (s TEXT NOT NULL, p TEXT NOT NULL, o TEXT NOT NULL, g INTEGER NOT NULL)"
        )
        conn.execute("CREATE INDEX idx_spo ON triples (s, p, o)")
        conn.execute("CREATE INDEX idx_pos ON triples (p, o, s)")
        conn.execute("CREATE INDEX idx_osp ON triples (o, s, p)")
        preds = ("likes", "plays", "links", "owns")
        t0 = time.perf_counter_ns()
        batch = []
        for i in range(n_rows):
            s = f"e:{i:08d}"
            p = preds[i & 3]
            o = (
                f"e:{_link_target_index(i, n_rows):08d}"
                if p == "links"
                else f"v:{(i * 17) % 1024:04d}"
            )
            batch.append((s, p, o, 1))
            if len(batch) >= 5000:
                conn.executemany("INSERT INTO triples (s, p, o, g) VALUES (?, ?, ?, ?)", batch)
                batch.clear()
        if batch:
            conn.executemany("INSERT INTO triples (s, p, o, g) VALUES (?, ?, ?, ?)", batch)
        conn.commit()
        ingest_ms = (time.perf_counter_ns() - t0) / 1e6
        verified_rows = int(conn.execute("SELECT COUNT(*) FROM triples").fetchone()[0])
        if verified_rows != n_rows:
            raise AssertionError(f"tier_{n_rows} row count mismatch: {verified_rows} != {n_rows}")
        size_bytes = _db_bytes(db_path)

        point_sql = "SELECT s, p, o FROM triples WHERE s = ? AND p = ?"
        prefix_sql = "SELECT s, p, o FROM triples WHERE p = ? AND o = ? LIMIT 32"
        twohop_sql = (
            "SELECT t2.o FROM triples t1 "
            "JOIN triples t2 ON t2.s = t1.o AND t2.p = 'links' "
            "WHERE t1.s = ? AND t1.p = 'links' LIMIT 16"
        )
        sample_point_idx = 2 if n_rows >= 3 else 0
        sample_point = (f"e:{sample_point_idx:08d}", preds[sample_point_idx & 3])
        sample_prefix = ("likes", "v:0000")
        sample_twohop = ("e:00000002",)
        plans = {
            "point": audit_explain_plan(conn, point_sql, sample_point, f"tier_{n_rows}_point"),
            "prefix": audit_explain_plan(conn, prefix_sql, sample_prefix, f"tier_{n_rows}_prefix"),
            "two_hop": audit_explain_plan(conn, twohop_sql, sample_twohop, f"tier_{n_rows}_twohop"),
        }

        # Warmup
        for _ in range(min(25, iters)):
            conn.execute(point_sql, sample_point).fetchall()
            conn.execute(prefix_sql, sample_prefix).fetchall()
            conn.execute(twohop_sql, sample_twohop).fetchall()

        point_us: list[float] = []
        prefix_us: list[float] = []
        twohop_us: list[float] = []
        point_hits = 0
        point_total = 0
        prefix_hits = 0
        prefix_total = 0
        twohop_hits = 0
        twohop_total = 0
        for _ in range(iters):
            k = rng.randrange(0, n_rows)
            sk = f"e:{k:08d}"
            pk = preds[k & 3]
            t_a = time.perf_counter_ns()
            p_rows = conn.execute(point_sql, (sk, pk)).fetchall()
            point_us.append((time.perf_counter_ns() - t_a) / 1000.0)
            if p_rows:
                point_hits += 1
                point_total += len(p_rows)

            like_idx = (k // 4) * 4
            ok = f"v:{(like_idx * 17) % 1024:04d}"
            t_b = time.perf_counter_ns()
            pr_rows = conn.execute(prefix_sql, ("likes", ok)).fetchall()
            prefix_us.append((time.perf_counter_ns() - t_b) / 1000.0)
            if pr_rows:
                prefix_hits += 1
                prefix_total += len(pr_rows)

            lk = (k // 4) * 4 + 2
            if lk >= n_rows:
                lk = 2
            t_c = time.perf_counter_ns()
            th_rows = conn.execute(twohop_sql, (f"e:{lk:08d}",)).fetchall()
            twohop_us.append((time.perf_counter_ns() - t_c) / 1000.0)
            if th_rows:
                twohop_hits += 1
                twohop_total += len(th_rows)

        if point_total <= 0:
            raise AssertionError(f"tier_{n_rows} point_lookup returned 0 total rows")
        if prefix_total <= 0:
            raise AssertionError(f"tier_{n_rows} prefix_scan returned 0 total rows")
        if n_rows >= 3 and twohop_total <= 0:
            raise AssertionError(f"tier_{n_rows} two_hop_join returned 0 total rows")

        return {
            "materialized_rows": verified_rows,
            "ingest_ms": round(ingest_ms, 2),
            "rows_per_sec": round(verified_rows / max(ingest_ms / 1000.0, 1e-6), 1),
            "db_bytes": size_bytes,
            "bytes_per_row": round(size_bytes / verified_rows, 2),
            "plans": plans,
            "point_lookup": summarize_samples(
                point_us, nonempty_hits=point_hits, total_rows_returned=point_total
            ),
            "prefix_scan": summarize_samples(
                prefix_us, nonempty_hits=prefix_hits, total_rows_returned=prefix_total
            ),
            "two_hop_join": summarize_samples(
                twohop_us, nonempty_hits=twohop_hits, total_rows_returned=twohop_total
            ),
        }
    finally:
        conn.close()


def _run_sharding_check(tmpdir: Path, tiers: list[int], iters: int, shards: int, rng: random.Random) -> dict:
    shard_rows = min(max(min(tiers), shards * 50), 20_000)
    conns: list[sqlite3.Connection] = []
    counts = [0] * shards
    try:
        for sid in range(shards):
            c = sqlite3.connect(str(tmpdir / f"shard_{sid:02d}.sqlite3"))
            c.execute("PRAGMA journal_mode=WAL")
            c.execute("CREATE TABLE triples (s TEXT PRIMARY KEY, p TEXT NOT NULL, o TEXT NOT NULL)")
            conns.append(c)
        per_shard: list[list[tuple[str, str, str]]] = [[] for _ in range(shards)]
        for i in range(shard_rows):
            s = f"s:{i:08d}"
            sid = shard_for_subject(s, shards)
            per_shard[sid].append((s, "tag", f"v:{i % 64:02d}"))
            counts[sid] += 1
        for sid, rows in enumerate(per_shard):
            conns[sid].executemany("INSERT INTO triples (s, p, o) VALUES (?, ?, ?)", rows)
            conns[sid].commit()

        shard_plan = audit_explain_plan(
            conns[0], "SELECT o FROM triples WHERE s = ?", ("s:00000000",), "shard_00_point"
        )

        # Verify exact cross-shard total & zero bleed
        total_found = 0
        for sid, c in enumerate(conns):
            got = [r[0] for r in c.execute("SELECT s FROM triples").fetchall()]
            for s in got:
                if shard_for_subject(s, shards) != sid:
                    raise AssertionError(f"cross-shard bleed in shard {sid} for {s}")
            total_found += len(got)
        if total_found != shard_rows:
            raise AssertionError(f"shard aggregation mismatch: {total_found} != {shard_rows}")

        lookup_us: list[float] = []
        lookup_hits = 0
        for _ in range(iters):
            k = rng.randrange(0, shard_rows)
            sk = f"s:{k:08d}"
            sid = shard_for_subject(sk, shards)
            t_a = time.perf_counter_ns()
            row = conns[sid].execute("SELECT o FROM triples WHERE s = ?", (sk,)).fetchone()
            lookup_us.append((time.perf_counter_ns() - t_a) / 1000.0)
            if row is None:
                raise AssertionError(f"missing routed key {sk} in shard {sid}")
            lookup_hits += 1

        return {
            "shards": shards,
            "materialized_rows": total_found,
            "min_shard_rows": min(counts),
            "max_shard_rows": max(counts),
            "counts": counts,
            "plan": shard_plan,
            "point_lookup": summarize_samples(
                lookup_us, nonempty_hits=lookup_hits, total_rows_returned=lookup_hits
            ),
        }
    finally:
        for c in conns:
            c.close()


def _run_worker_body(cfg: dict) -> dict:
    """Single shared worker body invoked inside a dedicated child interpreter."""
    mode = cfg["mode"]
    result: dict = {"ok": True, "mode": mode}
    if mode == "rss_probe":
        buf = bytearray(48 * 1024 * 1024)
        step = 4096
        buf[::step] = b"\x5a" * ((len(buf) + step - 1) // step)
        result["allocated_bytes"] = len(buf)
        return result
    if mode == "scale":
        tiers = [int(t) for t in cfg["tiers"]]
        if len(set(tiers)) != len(tiers):
            raise ValueError(f"duplicate tier values are not allowed: {tiers!r}")
        iters = int(cfg["latency_iters"])
        shards = int(cfg["shards"])
        seed = int(cfg["seed"])
        work_dir = Path(cfg["work_dir"])
        rng = random.Random(seed)
        result["tiers"] = [_run_scale_tier(work_dir, n_rows, iters, rng) for n_rows in tiers]
        result["sharding"] = _run_sharding_check(work_dir, tiers, iters, shards, rng)
        return result
    raise ValueError(f"unknown mode: {mode}")


def _wait4_ru_maxrss_kib(pid: int) -> tuple[int, int | None]:
    reaped_pid, raw_status, rusage = os.wait4(pid, 0)
    if reaped_pid != pid:
        raise RuntimeError(f"wait4({pid}) returned unexpected pid {reaped_pid}")
    if os.WIFEXITED(raw_status):
        rc = os.WEXITSTATUS(raw_status)
    elif os.WIFSIGNALED(raw_status):
        rc = -os.WTERMSIG(raw_status)
    else:
        rc = -1
    ru_maxrss = int(rusage.ru_maxrss) if rusage is not None and rusage.ru_maxrss > 0 else None
    return rc, ru_maxrss


def run_worker_in_child(config: dict) -> tuple[dict, dict[str, int | None]]:
    """Run `_run_worker_body` in a dedicated child process with parent-owned temp dir,
    concurrent stderr drain thread, live VmHWM sampling, and wait4 ru_maxrss."""
    script_dir = str(Path(__file__).resolve().parent)
    bootstrap = (
        "import json, signal, sys; "
        "signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGTERM}); "
        f"sys.path.insert(0, {script_dir!r}); "
        "import super_e2e_scale_latency as m; "
        "cfg = json.loads(sys.stdin.readline()); "
        "res = m._run_worker_body(cfg); "
        "print(json.dumps(res), flush=True); "
        "sys.stdin.readline()"
    )
    env = os.environ.copy()
    env["PYTHONDONTWRITEBYTECODE"] = "1"

    prev_sigterm = _UNSET
    installed_sigterm = False
    old_sigmask = None
    is_main_thread = threading.current_thread() is threading.main_thread()
    work_dir: str | None = None
    proc: subprocess.Popen[str] | None = None
    stderr_thread: threading.Thread | None = None
    stderr_chunks: list[str] = []
    stderr_len = 0
    defer_sigterm = True
    sigterm_pending = False
    exiting_via_sigterm = False

    def _handle_sigterm(_signum: int, _frame: object) -> None:
        nonlocal defer_sigterm, sigterm_pending
        if defer_sigterm:
            sigterm_pending = True
            return
        defer_sigterm = True
        raise SystemExit(143)

    try:
        try:
            # CPython on Linux can run Python signal handlers on the main thread
            # when another thread without SIGTERM blocked catches a process-directed
            # kill(pid, SIGTERM), even while SIGTERM is blocked in the main thread's
            # mask. Keep defer_sigterm=True across handler installation, mkdtemp,
            # Popen, stderr_thread.start(), stdin setup, and cleanup so
            # _handle_sigterm only raises SystemExit(143) during the interruptible
            # wait window and never corrupts prev_sigterm, old_sigmask, or work_dir.
            if is_main_thread:
                old_sigmask = signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGTERM})
                prev_sigterm = signal.getsignal(signal.SIGTERM)
                if prev_sigterm != signal.SIG_IGN:
                    installed_sigterm = True
                    prev_sigterm = signal.signal(signal.SIGTERM, _handle_sigterm)

            work_dir = tempfile.mkdtemp(prefix="super_e2e_sql_")

            child_cfg = dict(config)
            if child_cfg.get("mode") == "scale":
                child_cfg["work_dir"] = work_dir

            try:
                proc = subprocess.Popen(
                    [sys.executable, "-B", "-u", "-c", bootstrap],
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                    env=env,
                )
                assert proc.stdin is not None and proc.stdout is not None and proc.stderr is not None

                def _drain_stderr() -> None:
                    nonlocal stderr_len
                    assert proc is not None and proc.stderr is not None
                    while True:
                        chunk = proc.stderr.read(4096)
                        if not chunk:
                            break
                        remaining = _MAX_STDERR_BYTES - stderr_len
                        if remaining > 0:
                            take = chunk[:remaining]
                            stderr_chunks.append(take)
                            stderr_len += len(take)

                stderr_thread = threading.Thread(target=_drain_stderr, daemon=True)
                stderr_thread.start()

                if proc.pid == 0 or proc.pid == os.getpid():
                    raise RuntimeError(f"invalid child pid {proc.pid}")
                proc.stdin.write(json.dumps(child_cfg) + "\n")
                proc.stdin.flush()

                unblock_for_wait = (
                    is_main_thread
                    and installed_sigterm
                    and prev_sigterm != signal.SIG_IGN
                    and old_sigmask is not None
                    and signal.SIGTERM not in old_sigmask
                )
                if unblock_for_wait:
                    if sigterm_pending:
                        exiting_via_sigterm = True
                        raise SystemExit(143)
                    defer_sigterm = False
                    signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGTERM})
                    if sigterm_pending:
                        defer_sigterm = True
                        exiting_via_sigterm = True
                        raise SystemExit(143)

                out_line = proc.stdout.readline()
                if not out_line:
                    proc.wait()
                    defer_sigterm = True
                    if is_main_thread and old_sigmask is not None:
                        signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGTERM})
                    if stderr_thread.is_alive():
                        stderr_thread.join(timeout=5)
                    raise RuntimeError(
                        f"child worker exited without output (rc={proc.returncode}): {''.join(stderr_chunks)}"
                    )
                vm_hwm_kib = read_child_vm_hwm_kib(proc.pid)
                proc.stdin.write("EXIT\n")
                proc.stdin.flush()
                proc.stdin.close()
                rc, ru_maxrss_kib = _wait4_ru_maxrss_kib(proc.pid)
                proc.returncode = rc
                defer_sigterm = True
                if is_main_thread and old_sigmask is not None:
                    signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGTERM})
                if stderr_thread.is_alive():
                    stderr_thread.join(timeout=5)
                stderr_text = "".join(stderr_chunks)
                if rc != 0:
                    raise RuntimeError(f"child worker failed (exit={rc}): {stderr_text}")
                payload = json.loads(out_line)
                rss = {
                    "pid": proc.pid,
                    "vm_hwm_kib": vm_hwm_kib,
                    "ru_maxrss_kib": ru_maxrss_kib,
                }
                return payload, rss
            except BaseException as exc:
                defer_sigterm = True
                if isinstance(exc, SystemExit) and exc.code == 143:
                    exiting_via_sigterm = True
                if is_main_thread and old_sigmask is not None:
                    signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGTERM})
                if proc is not None and proc.returncode is None:
                    try:
                        proc.kill()
                    except ProcessLookupError:
                        pass
                    try:
                        reaped_pid, raw_status, _ = os.wait4(proc.pid, 0)
                        if reaped_pid == proc.pid:
                            proc.returncode = (
                                os.WEXITSTATUS(raw_status)
                                if os.WIFEXITED(raw_status)
                                else (-os.WTERMSIG(raw_status) if os.WIFSIGNALED(raw_status) else -1)
                            )
                    except ChildProcessError:
                        pass
                raise
            finally:
                defer_sigterm = True
                if proc is not None:
                    for stream in (proc.stdin, proc.stdout):
                        if stream is not None and not stream.closed:
                            try:
                                stream.close()
                            except OSError:
                                pass
                if stderr_thread is not None and stderr_thread.is_alive():
                    stderr_thread.join(timeout=5)
                if (
                    proc is not None
                    and proc.stderr is not None
                    and not proc.stderr.closed
                    and (stderr_thread is None or not stderr_thread.is_alive())
                ):
                    try:
                        proc.stderr.close()
                    except OSError:
                        pass
        finally:
            defer_sigterm = True
            try:
                if is_main_thread and old_sigmask is not None:
                    signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGTERM})
                if work_dir is not None:
                    shutil.rmtree(work_dir, ignore_errors=True)
            finally:
                if is_main_thread:
                    try:
                        if (
                            installed_sigterm
                            and prev_sigterm is not _UNSET
                            and prev_sigterm is not None
                        ):
                            signal.signal(signal.SIGTERM, prev_sigterm)
                    finally:
                        if old_sigmask is not None:
                            signal.pthread_sigmask(signal.SIG_SETMASK, old_sigmask)
    finally:
        if is_main_thread and sigterm_pending and not exiting_via_sigterm:
            signal.pthread_kill(threading.get_ident(), signal.SIGTERM)


def _check_disk_space(min_bytes: int) -> None:
    usage = shutil.disk_usage(tempfile.gettempdir())
    if usage.free < min_bytes:
        raise RuntimeError(
            f"insufficient free disk space in {tempfile.gettempdir()}: {usage.free} < {min_bytes} bytes"
        )


def _find_paths_ge_100ms(report: dict) -> list[dict[str, object]]:
    slow: list[dict[str, object]] = []
    for tier in report.get("tiers", []):
        n_rows = tier["materialized_rows"]
        for metric in ("point_lookup", "prefix_scan", "two_hop_join"):
            stats = tier[metric]
            if stats["p99_us"] >= 100_000.0:
                slow.append({
                    "path": f"tier_{n_rows}.{metric}",
                    "p50_us": stats["p50_us"],
                    "p95_us": stats["p95_us"],
                    "p99_us": stats["p99_us"],
                    "plan_to_sub_10ms_or_1ms": (
                        "Ensure covering composite index + WAL mmap_size + statement cache + "
                        "bounded page size / partition shard to reach <10ms or <1ms p99."
                    ),
                })
    sharding = report.get("sharding")
    if sharding and sharding["point_lookup"]["p99_us"] >= 100_000.0:
        stats = sharding["point_lookup"]
        slow.append({
            "path": "sharding.point_lookup",
            "p50_us": stats["p50_us"],
            "p95_us": stats["p95_us"],
            "p99_us": stats["p99_us"],
            "plan_to_sub_10ms_or_1ms": "Keep prepared statement handles cached per shard and tune SQLite cache_size.",
        })
    return slow


def run_selftest() -> dict:
    # 1. Strict CLI parser rejection tests (#3352)
    bad_argvs = [
        ["--unknown"],
        ["positional"],
        ["--selftest", "--tiers", "100"],
        ["--selftest", "--latency-iters", "10"],
        ["--selftest", "--shards", "16"],
        ["--selftest", "--seed", "1"],
        ["--selftest", "--max-rss-mib", "256"],
        ["--selftest", "--allow-100ms-issue", "#27667"],
        ["--selftest", "--selftest"],
        ["--tiers", ""],
        ["--tiers", "0"],
        ["--tiers", "-5"],
        ["--tiers", "100,0"],
        ["--tiers", "10,10"],
        ["--tiers", " 10 "],
        ["--tiers", "10\n"],
        ["--tiers", "10, 20"],
        ["--tiers", "100", "--tiers", "200"],
        ["--latency-iters", "0"],
        ["--latency-iters", " 10 "],
        ["--latency-iters", "10\n"],
        ["--shards", "0"],
        ["--shards", "512"],
        ["--seed", "-0"],
        ["--seed", "00"],
        ["--seed", "01"],
        ["--seed", "-01"],
        ["--seed", " 1 "],
        ["--seed", "1\n"],
        ["--seed", "abc"],
        ["--max-rss-mib", "0"],
        ["--allow-100ms-issue", "#0"],
        ["--allow-100ms-issue", " #27657 "],
        ["--allow-100ms-issue", "#27657\n"],
        ["--allow-100ms-issue", "https://github.com/other/repo/issues/1"],
    ]
    for argv in bad_argvs:
        try:
            with contextlib.redirect_stderr(io.StringIO()):
                parse_args(argv)
        except SystemExit as exc:
            assert exc.code == 2, f"expected exit 2 for {argv!r}, got {exc.code}"
        else:
            raise AssertionError(f"parser accepted invalid argv: {argv!r}")
    assert parse_args(["--seed", "0"]).seed == 0

    # 2. VmHWM parser & self-PID guard
    assert parse_proc_status_vm_hwm_kib("Name:\tpy\nVmHWM:\t  20480 kB\nVmRSS:\t 1024 kB\n") == 20480
    assert parse_proc_status_vm_hwm_kib("VmHWM: 100 kB\n") == 100
    assert parse_proc_status_vm_hwm_kib("VmHWM:\t100 kB\n") == 100
    for bad in [
        "",
        "VmRSS:\t100 kB\n",
        "VmHWM:100 kB\n",
        "VmHWM:\t0 kB\n",
        "VmHWM:\t00100 kB\n",
        "VmHWM:\t-1 kB\n",
        "VmHWM:\t10 MB\n",
        "VmHWM:\t10  kB\n",
        "VmHWM:\t10 kB \n",
        "VmHWM:\t10 kB\r\n",
        "VmHWM:\t10 kB\vVmRSS:\t1 kB\n",
        "VmHWM:\t10 kB\u2028VmRSS:\t1 kB\n",
        "VmHWM:\t10 kB extra\n",
        "VmHWM:\t10 kB\nVmHWM:\t20 kB\n",
    ]:
        try:
            parse_proc_status_vm_hwm_kib(bad)
        except ValueError:
            pass
        else:
            raise AssertionError(f"VmHWM parser accepted invalid text: {bad!r}")
    for bad_pid in (0, os.getpid()):
        try:
            read_child_vm_hwm_kib(bad_pid)
        except ValueError:
            pass
        else:
            raise AssertionError(f"read_child_vm_hwm_kib accepted invalid pid {bad_pid}")

    # 3. Real child RSS probe (48 MiB touched bytearray)
    probe_payload, probe_rss = run_worker_in_child({"mode": "rss_probe"})
    assert probe_payload["allocated_bytes"] == 48 * 1024 * 1024
    assert probe_rss["pid"] != os.getpid()
    assert probe_rss["vm_hwm_kib"] is not None and probe_rss["vm_hwm_kib"] >= 40_000, (
        f"expected >= 40_000 KiB VmHWM for 48 MiB child, got {probe_rss}"
    )

    # 4. Percentiles & issue ref validation
    assert percentile_us([float(x) for x in range(1, 101)], 50) == 50.0
    assert percentile_us([float(x) for x in range(1, 101)], 95) == 95.0
    assert percentile_us([float(x) for x in range(1, 101)], 99) == 99.0
    assert is_valid_issue_ref("#27657")
    assert is_valid_issue_ref("https://github.com/developing-today/code/issues/27657")
    assert not is_valid_issue_ref("#01")
    assert not is_valid_issue_ref(" #27657 ")
    assert not is_valid_issue_ref("#27657\n")
    assert not is_valid_issue_ref("https://github.com/evil/code/issues/1")

    # 5. 16-shard routing balance check
    counts = [0] * 16
    for i in range(1600):
        counts[shard_for_subject(f"k:{i:06d}", 16)] += 1
    assert sum(counts) == 1600 and min(counts) > 0 and max(counts) <= 200

    # 6. SQLite WAL + composite index + FTS5 + negative mutant EXPLAIN QUERY PLAN audits
    negative_plan_mutants: list[tuple[str, list[str]]] = [
        ("empty", []),
        ("scan_triples", ["SCAN triples"]),
        ("aliased_scan_t1", ["SCAN t1"]),
        (
            "mixed_search_then_scan_t1",
            ["SEARCH t2 USING COVERING INDEX idx_spo (s=? AND p=?)", "SCAN t1"],
        ),
        (
            "mixed_search_then_scan_i",
            ["SEARCH t USING COVERING INDEX idx_spo (s=? AND p=?)", "SCAN i"],
        ),
        ("literal_constant_row_table", ["SCAN constant row"]),
        ("select_1_constant_row", ["SCAN CONSTANT ROW"]),
        (
            "mixed_fts_and_bad_scan",
            ["SCAN docs_fts VIRTUAL TABLE INDEX 0:M0", "SCAN triples"],
        ),
        (
            "mixed_lowercase_scan_t1",
            ["SEARCH t USING INDEX idx (s=?)", "scan t1"],
        ),
        (
            "temp_btree_order_by",
            ["SEARCH t USING INDEX idx (s=?)", "USE TEMP B-TREE FOR ORDER BY"],
        ),
        (
            "temporary_b_tree_step",
            ["SEARCH t USING INDEX idx (s=?)", "TEMPORARY B-TREE"],
        ),
        (
            "co_routine_sub",
            ["SEARCH t USING INDEX idx (s=?)", "CO-ROUTINE sub"],
        ),
        (
            "materialize_sub",
            ["SEARCH t USING INDEX idx (s=?)", "MATERIALIZE sub"],
        ),
        (
            "materialized_sub",
            ["SEARCH t USING INDEX idx (s=?)", "MATERIALIZED sub"],
        ),
        (
            "vtable_index_disallowed_by_default",
            ["SCAN docs_fts VIRTUAL TABLE INDEX 0:M0"],
        ),
        (
            "vtable_unicode_digit_default",
            ["SCAN docs_fts VIRTUAL TABLE INDEX \u0660:M1"],
        ),
        (
            "union_using_temp_btree",
            ["SEARCH t USING INDEX idx (s=?)", "UNION USING TEMP B-TREE"],
        ),
        (
            "intersect_using_temp_btree",
            ["SEARCH t USING INDEX idx (s=?)", "INTERSECT USING TEMP B-TREE"],
        ),
        (
            "except_using_temp_btree",
            ["SEARCH t USING INDEX idx (s=?)", "EXCEPT USING TEMP B-TREE"],
        ),
        ("fake_using_index", ["FAKE USING INDEX"]),
        ("bare_search_u", ["SEARCH u"]),
        ("lowercase_search_u", ["search u"]),
        (
            "mixed_search_then_bare_search_u",
            ["SEARCH t USING INDEX idx (s=?)", "SEARCH u"],
        ),
        (
            "search_automatic_covering_index",
            ["SEARCH t USING AUTOMATIC COVERING INDEX (x=?)"],
        ),
        (
            "search_integer_primary_key",
            ["SEARCH u USING INTEGER PRIMARY KEY (rowid=?)"],
        ),
        (
            "search_missing_parens",
            ["SEARCH t USING INDEX idx"],
        ),
        (
            "search_empty_parens",
            ["SEARCH t USING INDEX idx ()"],
        ),
        (
            "search_extra_parens_unindexed",
            ["SEARCH t USING INDEX idx (s=?) (UNINDEXED)"],
        ),
        (
            "search_or_bad_parens",
            ["SEARCH t USING INDEX idx (s=?) OR BAD (y=?)"],
        ),
        (
            "search_nested_search_word",
            ["SEARCH t USING INDEX idx (s=? AND SEARCH u)"],
        ),
        (
            "search_unbalanced_open_paren",
            ["SEARCH t USING INDEX idx (s=?"],
        ),
        (
            "search_unbalanced_close_paren",
            ["SEARCH t USING INDEX idx (s=?))"],
        ),
        (
            "search_control_vt",
            ["SEARCH t USING INDEX idx (s=?)\x0b"],
        ),
        (
            "search_control_ls",
            ["SEARCH t USING INDEX idx (s=?)\u2028"],
        ),
        (
            "search_control_nul",
            ["SEARCH t USING INDEX idx (s=?\x00)"],
        ),
        (
            "search_nested_scan_word",
            ["SEARCH t USING INDEX idx (s=? AND SCAN u)"],
        ),
        (
            "use_tab_temp_btree",
            ["SEARCH t USING INDEX idx (s=?)", "USE\tTEMP B-TREE"],
        ),
        (
            "use_temp_nbsp_btree",
            ["SEARCH t USING INDEX idx (s=?)", "USE TEMP\xa0B-TREE"],
        ),
        (
            "using_temporary_table",
            ["SEARCH t USING INDEX idx (s=?)", "USING TEMPORARY TABLE"],
        ),
        (
            "bloom_filter",
            ["SEARCH t USING INDEX idx (s=?)", "BLOOM FILTER"],
        ),
        (
            "bloom_nnbsp_filter",
            ["SEARCH t USING INDEX idx (s=?)", "BLOOM\u202fFILTER"],
        ),
        (
            "use_nnbsp_temp_btree",
            ["SEARCH t USING INDEX idx (s=?)", "USE\u202fTEMP B-TREE"],
        ),
        (
            "plain_detail_control_nl",
            ["SEARCH t USING INDEX idx (s=?)", "NOTE\n"],
        ),
    ]
    for mutant_name, mutant_details in negative_plan_mutants:
        try:
            audit_explain_plan_details(mutant_details, f"mutant_{mutant_name}")
        except AssertionError:
            pass
        else:
            raise AssertionError(f"audit_explain_plan_details accepted bad plan {mutant_name}: {mutant_details!r}")
    for bad_search in (
        "SEARCH t USING INDEX idx (s=?)\x0b",
        "SEARCH t USING INDEX idx (s=?)\u2028",
        "SEARCH t USING INDEX idx (s=?\x00)",
        "SEARCH t USING INDEX idx (s=? AND SCAN u)",
    ):
        assert not _has_valid_indexed_search(bad_search), (
            f"_has_valid_indexed_search accepted bad detail: {bad_search!r}"
        )
    # Ensure identifier substrings do not false-positive against disallowed keywords.
    assert audit_explain_plan_details(
        ["SEARCH scan_tbl USING INDEX materialized_idx (s=?)"],
        "direct_identifier_substring_ok",
    ) == ["SEARCH scan_tbl USING INDEX materialized_idx (s=?)"]

    allow_vtable_negative_mutants: list[tuple[str, list[str], frozenset[str] | None]] = [
        (
            "vtable_unicode_digit_allow",
            ["SCAN docs_fts VIRTUAL TABLE INDEX \u0660:M1"],
            None,
        ),
        (
            "vtable_unverified_table_allow",
            ["SCAN foo VIRTUAL TABLE INDEX 0:M1"],
            frozenset(),
        ),
        (
            "vtable_trailing_nl_allow",
            ["SCAN docs_fts VIRTUAL TABLE INDEX 0:M1\n"],
            None,
        ),
    ]
    for mutant_name, mutant_details, verified in allow_vtable_negative_mutants:
        try:
            audit_explain_plan_details(
                mutant_details,
                f"mutant_{mutant_name}",
                allow_virtual_table_index=True,
                verified_virtual_tables=verified,
            )
        except AssertionError:
            pass
        else:
            raise AssertionError(
                f"audit_explain_plan_details accepted bad vtable plan {mutant_name}: {mutant_details!r}"
            )
    assert audit_explain_plan_details(
        ["SCAN docs_fts VIRTUAL TABLE INDEX 0:M1"],
        "direct_ascii_vtable_ok",
        allow_virtual_table_index=True,
    ) == ["SCAN docs_fts VIRTUAL TABLE INDEX 0:M1"]
    assert audit_explain_plan_details(
        ["SEARCH t USING COVERING INDEX idx (s=ANY(a))"],
        "direct_nested_any_search_ok",
    ) == ["SEARCH t USING COVERING INDEX idx (s=ANY(a))"]
    assert audit_explain_plan_details(
        ["SEARCH t USING INDEX idx (s=?) LEFT-JOIN"],
        "direct_left_join_search_ok",
    ) == ["SEARCH t USING INDEX idx (s=?) LEFT-JOIN"]

    real_negative_rejected = 0
    with tempfile.TemporaryDirectory(prefix="super_e2e_selftest_") as td:
        td_path = Path(td)
        conn = sqlite3.connect(str(td_path / "audit.sqlite3"))
        try:
            conn.execute("PRAGMA journal_mode=WAL")
            conn.execute("CREATE TABLE triples (s TEXT, p TEXT, o TEXT)")
            conn.execute("CREATE INDEX idx_spo ON triples (s, p, o)")
            conn.execute("CREATE TABLE u (id INTEGER PRIMARY KEY, x INT)")
            conn.execute('CREATE TABLE "constant row" (x INT)')
            conn.execute('CREATE TABLE "foo VIRTUAL TABLE INDEX" (x INT)')
            conn.execute('CREATE TABLE "foo VIRTUAL TABLE INDEX 0:M1" (x INT)')
            conn.execute("CREATE TABLE plain (body TEXT)")
            conn.execute("INSERT INTO plain VALUES ('arcade')")
            conn.execute('CREATE TABLE "docs_fts VIRTUAL TABLE INDEX 0:M1" (body TEXT)')
            conn.execute('INSERT INTO "docs_fts VIRTUAL TABLE INDEX 0:M1" VALUES (\'arcade\')')
            conn.executemany(
                "INSERT INTO triples VALUES (?, ?, ?)",
                [(f"e:{i}", "p", f"v:{i}") for i in range(200)],
            )
            point_plan = audit_explain_plan(
                conn,
                "SELECT s, p, o FROM triples WHERE s = ? AND p = ?",
                ("e:1", "p"),
                "selftest_point",
            )
            conn.execute("CREATE VIRTUAL TABLE docs_fts USING fts5(body)")
            conn.execute("INSERT INTO docs_fts(body) VALUES ('arcade warehouse tube')")
            fts_plan = audit_explain_plan(
                conn,
                "SELECT body FROM docs_fts WHERE docs_fts MATCH ?",
                ("arcade",),
                "selftest_fts5",
                allow_virtual_table_index=True,
            )
            fts_upper_plan = audit_explain_plan(
                conn,
                "SELECT body FROM DOCS_FTS WHERE DOCS_FTS MATCH ?",
                ("arcade",),
                "selftest_fts5_upper",
                allow_virtual_table_index=True,
            )
            # Confirm real SQLite negative plans are rejected too.
            for label, bad_sql, bad_params, allow_vtable in [
                ("real_scan_triples", "SELECT s FROM triples", (), False),
                ("real_scan_t1", "SELECT t1.s FROM triples t1", (), False),
                ("real_constant_row_tbl", 'SELECT x FROM "constant row"', (), False),
                ("real_select_1", "SELECT 1", (), False),
                ("real_fake_vtable_tbl_default", 'SELECT x FROM "foo VIRTUAL TABLE INDEX"', (), False),
                ("real_fake_vtable_tbl_allow", 'SELECT x FROM "foo VIRTUAL TABLE INDEX"', (), True),
                (
                    "real_fake_vtable_indexed_tbl_default",
                    'SELECT x FROM "foo VIRTUAL TABLE INDEX 0:M1"',
                    (),
                    False,
                ),
                (
                    "real_fake_vtable_indexed_tbl_allow",
                    'SELECT x FROM "foo VIRTUAL TABLE INDEX 0:M1"',
                    (),
                    True,
                ),
                (
                    "real_alias_spoof_vtable",
                    'SELECT body FROM plain AS "docs_fts VIRTUAL TABLE INDEX 0:M1"',
                    (),
                    True,
                ),
                (
                    "real_alias_spoof_join_fts",
                    'SELECT docs_fts.body FROM docs_fts JOIN plain AS "docs_fts VIRTUAL TABLE INDEX 0:M1" ON 1=1 WHERE docs_fts MATCH ?',
                    ("arcade",),
                    True,
                ),
                (
                    "real_same_db_colliding_vtable",
                    'SELECT body FROM "docs_fts VIRTUAL TABLE INDEX 0:M1"',
                    (),
                    True,
                ),
                (
                    "real_union_temp_btree",
                    "SELECT s FROM triples WHERE s = ? AND p = ? UNION SELECT s FROM triples WHERE s = ? AND p = ?",
                    ("e:1", "p", "e:2", "p"),
                    False,
                ),
                (
                    "real_intersect_temp_btree",
                    "SELECT s FROM triples WHERE s = ? AND p = ? INTERSECT SELECT s FROM triples WHERE s = ? AND p = ?",
                    ("e:1", "p", "e:2", "p"),
                    False,
                ),
                (
                    "real_except_temp_btree",
                    "SELECT s FROM triples WHERE s = ? AND p = ? EXCEPT SELECT s FROM triples WHERE s = ? AND p = ?",
                    ("e:1", "p", "e:2", "p"),
                    False,
                ),
                (
                    "real_correlated_scalar_subquery_search_u",
                    "SELECT t1.s, (SELECT u.x FROM u WHERE u.id = t1.o) FROM triples t1 WHERE t1.s = ? AND t1.p = ?",
                    ("e:1", "p"),
                    False,
                ),
            ]:
                try:
                    audit_explain_plan(
                        conn,
                        bad_sql,
                        bad_params,
                        label,
                        allow_virtual_table_index=allow_vtable,
                    )
                except AssertionError:
                    real_negative_rejected += 1
                else:
                    raise AssertionError(f"audit_explain_plan accepted unindexed SQL {label}: {bad_sql}")
            # Confirm TEMP tables shadowing docs_fts (directly or via spoofed alias/name) are rejected.
            conn.execute("CREATE TEMP TABLE docs_fts (body TEXT)")
            conn.execute('CREATE TEMP TABLE "docs_fts VIRTUAL TABLE INDEX 0:M1" (body TEXT)')
            try:
                for label, bad_sql in [
                    ("real_temp_shadow_docs_fts", "SELECT body FROM docs_fts"),
                    (
                        "real_temp_shadow_alias_spoof",
                        'SELECT body FROM docs_fts AS "docs_fts VIRTUAL TABLE INDEX 0:M1"',
                    ),
                    (
                        "real_temp_shadow_colliding_name",
                        'SELECT body FROM "docs_fts VIRTUAL TABLE INDEX 0:M1"',
                    ),
                ]:
                    try:
                        audit_explain_plan(
                            conn,
                            bad_sql,
                            (),
                            label,
                            allow_virtual_table_index=True,
                        )
                    except AssertionError:
                        real_negative_rejected += 1
                    else:
                        raise AssertionError(
                            f"audit_explain_plan accepted TEMP shadow SQL {label}: {bad_sql}"
                        )
            finally:
                conn.execute('DROP TABLE IF EXISTS temp."docs_fts VIRTUAL TABLE INDEX 0:M1"')
                conn.execute("DROP TABLE IF EXISTS temp.docs_fts")
        finally:
            conn.close()

        # Verify real mini tier produces non-zero rows across all 3 queries including two_hop_join.
        mini_tier = _run_scale_tier(td_path, 16, 16, random.Random(42))
        assert mini_tier["materialized_rows"] == 16
        assert mini_tier["point_lookup"]["total_rows_returned"] > 0
        assert mini_tier["prefix_scan"]["total_rows_returned"] > 0
        assert mini_tier["two_hop_join"]["total_rows_returned"] > 0

    return {
        "mode": "selftest",
        "ok": True,
        "rss_probe": probe_rss,
        "shard16_min": min(counts),
        "shard16_max": max(counts),
        "sqlite_point_plan": point_plan,
        "sqlite_fts5_plan": fts_plan,
        "sqlite_fts5_upper_plan": fts_upper_plan,
        "negative_plan_mutants_rejected": (
            len(negative_plan_mutants)
            + len(allow_vtable_negative_mutants)
            + real_negative_rejected
        ),
        "mini_tier_two_hop_rows": mini_tier["two_hop_join"]["total_rows_returned"],
    }


def _parse_positive_int(raw: str, name: str, upper: int | None = None) -> int:
    if not is_positive_ascii_int_str(raw):
        raise argparse.ArgumentTypeError(f"invalid {name} value (expected positive integer): {raw!r}")
    val = int(raw, 10)
    if val > _MAX_SAFE_INT or (upper is not None and val > upper):
        raise argparse.ArgumentTypeError(f"{name} out of allowed range: {val}")
    return val


def _parse_tiers(raw: str) -> tuple[int, ...]:
    if not raw:
        raise argparse.ArgumentTypeError("--tiers requires a non-empty comma-separated list of positive integers")
    parts = raw.split(",")
    tiers = tuple(_parse_positive_int(p, "--tiers", upper=10_000_000) for p in parts)
    if len(set(tiers)) != len(tiers):
        raise argparse.ArgumentTypeError(f"duplicate values in --tiers are not allowed: {raw!r}")
    return tiers


def _parse_seed(raw: str) -> int:
    if raw == "0":
        return 0
    digits = raw[1:] if raw.startswith("-") else raw
    if not is_positive_ascii_int_str(digits):
        raise argparse.ArgumentTypeError(f"invalid --seed value: {raw!r}")
    val = int(raw, 10)
    if val < -_MAX_SAFE_INT or val > _MAX_SAFE_INT:
        raise argparse.ArgumentTypeError(f"--seed out of safe integer range: {val}")
    return val


def _parse_issue_ref(raw: str) -> str:
    if not is_valid_issue_ref(raw):
        raise argparse.ArgumentTypeError(f"invalid --allow-100ms-issue value: {raw!r}")
    return raw


class _SingleStoreAction(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, None) is not None:
            parser.error(f"duplicate option {option_string}")
        setattr(namespace, self.dest, values)


class _SingleStoreTrueAction(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, False):
            parser.error(f"duplicate option {option_string}")
        setattr(namespace, self.dest, True)


def parse_args(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--selftest", action=_SingleStoreTrueAction, nargs=0, default=False, help="Run isolated stdlib self-tests")
    p.add_argument("--json", action=_SingleStoreTrueAction, nargs=0, default=False, help="Emit JSON output")
    p.add_argument("--tiers", action=_SingleStoreAction, type=_parse_tiers, default=None, help="Comma-separated unique materialized SQLite row counts")
    p.add_argument(
        "--latency-iters",
        action=_SingleStoreAction,
        type=lambda s: _parse_positive_int(s, "--latency-iters", upper=100_000),
        default=None,
        help="Warm query iterations per metric",
    )
    p.add_argument(
        "--shards",
        action=_SingleStoreAction,
        type=lambda s: _parse_positive_int(s, "--shards", upper=256),
        default=None,
        help="SQLite shard count for routing test",
    )
    p.add_argument("--seed", action=_SingleStoreAction, type=_parse_seed, default=None, help="Deterministic PRNG seed")
    p.add_argument(
        "--max-rss-mib",
        action=_SingleStoreAction,
        type=lambda s: _parse_positive_int(s, "--max-rss-mib", upper=65_536),
        default=None,
        help="Maximum allowed child worker VmHWM RSS in MiB",
    )
    p.add_argument(
        "--allow-100ms-issue",
        action=_SingleStoreAction,
        type=_parse_issue_ref,
        default=None,
        help="Valid GitHub issue ref documenting any path >= 100ms p99",
    )
    args = p.parse_args(argv)
    if args.selftest:
        for opt, val in (
            ("--tiers", args.tiers),
            ("--latency-iters", args.latency_iters),
            ("--shards", args.shards),
            ("--seed", args.seed),
            ("--max-rss-mib", args.max_rss_mib),
            ("--allow-100ms-issue", args.allow_100ms_issue),
        ):
            if val is not None:
                p.error(f"{opt} cannot be combined with --selftest")
    else:
        if args.tiers is None:
            args.tiers = _DEFAULT_TIERS
        if args.latency_iters is None:
            args.latency_iters = _DEFAULT_LATENCY_ITERS
        if args.shards is None:
            args.shards = _DEFAULT_SHARDS
        if args.seed is None:
            args.seed = _DEFAULT_SEED
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.selftest:
        report = run_selftest()
        exit_code = 0
    else:
        try:
            _check_disk_space(_MIN_FREE_DISK_BYTES)
        except RuntimeError as exc:
            sys.stderr.write(f"Error: {exc}\n")
            return 2

        report, rss = run_worker_in_child({
            "mode": "scale",
            "tiers": list(args.tiers),
            "latency_iters": args.latency_iters,
            "shards": args.shards,
            "seed": args.seed,
        })
        report["child_rss"] = rss
        slow = _find_paths_ge_100ms(report)
        report["paths_ge_100ms"] = slow
        exit_code = 0
        if args.max_rss_mib is not None:
            limit_kib = args.max_rss_mib * 1024
            if rss["vm_hwm_kib"] is None or rss["vm_hwm_kib"] > limit_kib:
                report["ok"] = False
                report["rss_ceiling_exceeded"] = f"{rss['vm_hwm_kib']} KiB > {limit_kib} KiB"
                exit_code = 1
        if slow and args.allow_100ms_issue is None:
            report["ok"] = False
            exit_code = 1
        elif slow:
            report["allowed_100ms_issue"] = args.allow_100ms_issue

    if args.json:
        print(json.dumps(report, indent=2))
    else:
        status = "PASS" if report.get("ok") else "FAIL"
        print(f"{status} super_e2e_scale_latency ({report['mode']})")
    return exit_code


if __name__ == "__main__":
    def _cli_sigterm(_signum: int, _frame: object) -> None:
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        raise SystemExit(143)

    signal.signal(signal.SIGTERM, _cli_sigterm)
    try:
        raise SystemExit(main())
    except SystemExit as _exc:
        if _exc.code == 143:
            signal.signal(signal.SIGTERM, signal.SIG_IGN)
        raise
