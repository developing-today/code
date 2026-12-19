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
    2  Invalid CLI usage (unknown flag, duplicate flag, positional arg, bad value,
       disallowed flag combination) or insufficient free disk space.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time

_ISSUE_URL_PREFIX = "https://github.com/developing-today/code/issues/"
_MAX_SAFE_INT = (1 << 53) - 1
_MIN_FREE_DISK_BYTES = 512 * 1024 * 1024
_DEFAULT_TIERS = (10_000, 100_000)
_DEFAULT_LATENCY_ITERS = 500
_DEFAULT_SHARDS = 16
_DEFAULT_SEED = 20261218


def is_positive_ascii_int_str(raw: str) -> bool:
    return bool(raw) and not raw.startswith("0") and raw.isascii() and raw.isdigit() and int(raw, 10) >= 1


def is_valid_issue_ref(raw: str) -> bool:
    text = raw.strip()
    if text.startswith("#"):
        rest = text[1:]
        return is_positive_ascii_int_str(rest) and int(rest, 10) <= (1 << 64) - 1
    if text.startswith(_ISSUE_URL_PREFIX):
        rest = text[len(_ISSUE_URL_PREFIX) :]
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


def summarize_samples(samples_us: list[float]) -> dict[str, float | int]:
    return {
        "n": len(samples_us),
        "p50_us": percentile_us(samples_us, 50),
        "p95_us": percentile_us(samples_us, 95),
        "p99_us": percentile_us(samples_us, 99),
    }


def parse_proc_status_vm_hwm_kib(status_text: str) -> int:
    """Strictly parse `VmHWM: <positive-int> kB` from Linux /proc/<pid>/status."""
    found: int | None = None
    for line in status_text.splitlines():
        if line.startswith("VmHWM:"):
            if found is not None:
                raise ValueError("duplicate VmHWM line in /proc status")
            parts = line[len("VmHWM:") :].split()
            if len(parts) != 2:
                raise ValueError(f"malformed VmHWM line: {line!r}")
            num_s, unit = parts
            if unit != "kB":
                raise ValueError(f"expected unit 'kB' on VmHWM line, got {unit!r}")
            if not (num_s.isascii() and num_s.isdigit()):
                raise ValueError(f"non-digit VmHWM value: {num_s!r}")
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


def audit_explain_plan(conn: sqlite3.Connection, sql: str, params: tuple, label: str) -> list[str]:
    rows = conn.execute(f"EXPLAIN QUERY PLAN {sql}", params).fetchall()
    details = [str(r[3]) for r in rows]
    joined = " | ".join(details)
    if re.search(r"\bSCAN\s+triples\b", joined):
        raise AssertionError(f"{label} used unindexed full SCAN triples: {joined}")
    if not any(tok in joined for tok in ("USING INDEX", "USING COVERING INDEX", "VIRTUAL TABLE INDEX")):
        raise AssertionError(f"{label} missing expected index usage: {joined}")
    return details


def _wait4_ru_maxrss_kib(pid: int) -> tuple[int, int | None]:
    _, raw_status, rusage = os.wait4(pid, 0)
    if os.WIFEXITED(raw_status):
        rc = os.WEXITSTATUS(raw_status)
    elif os.WIFSIGNALED(raw_status):
        rc = -os.WTERMSIG(raw_status)
    else:
        rc = -1
    ru_maxrss = int(rusage.ru_maxrss) if rusage is not None and rusage.ru_maxrss > 0 else None
    return rc, ru_maxrss


# Executed inside a dedicated child interpreter so /proc/<pid>/status VmHWM and
# os.wait4(pid, 0) strictly measure the SQLite workload child process.
_CHILD_WORKER_SOURCE = r"""
import hashlib
import json
import os
from pathlib import Path
import random
import re
import sqlite3
import sys
import tempfile
import time

def pct_us(samples, pct):
    ordered = sorted(samples)
    idx = max(0, ((len(ordered) * pct + 99) // 100) - 1)
    return round(ordered[idx], 2)

def summarize(samples):
    return {
        "n": len(samples),
        "p50_us": pct_us(samples, 50),
        "p95_us": pct_us(samples, 95),
        "p99_us": pct_us(samples, 99),
    }

def audit_plan(conn, sql, params, label):
    rows = conn.execute("EXPLAIN QUERY PLAN " + sql, params).fetchall()
    details = [str(r[3]) for r in rows]
    joined = " | ".join(details)
    if re.search(r"\bSCAN\s+triples\b", joined):
        raise AssertionError(f"{label} used unindexed full SCAN triples: {joined}")
    if not any(t in joined for t in ("USING INDEX", "USING COVERING INDEX", "VIRTUAL TABLE INDEX")):
        raise AssertionError(f"{label} missing expected index usage: {joined}")
    return details

def shard_id(subject, n_shards):
    digest = hashlib.blake2b(subject.encode("utf-8"), digest_size=4).digest()
    return int.from_bytes(digest, "big") % n_shards

def db_bytes(base):
    total = 0
    for suffix in ("", "-wal", "-shm"):
        p = Path(str(base) + suffix)
        if p.exists():
            total += p.stat().st_size
    return total

cfg = json.loads(sys.stdin.readline())
mode = cfg["mode"]
result = {"ok": True, "mode": mode}

if mode == "rss_probe":
    buf = bytearray(48 * 1024 * 1024)
    step = 4096
    buf[::step] = b"\x5a" * ((len(buf) + step - 1) // step)
    result["allocated_bytes"] = len(buf)
elif mode == "scale":
    tiers = cfg["tiers"]
    iters = cfg["latency_iters"]
    shards = cfg["shards"]
    seed = cfg["seed"]
    rng = random.Random(seed)
    tier_reports = []
    with tempfile.TemporaryDirectory(prefix="super_e2e_sql_") as tmpdir:
        for n_rows in tiers:
            db_path = Path(tmpdir) / f"tier_{n_rows}.sqlite3"
            conn = sqlite3.connect(str(db_path))
            try:
                conn.execute("PRAGMA journal_mode=WAL")
                conn.execute("PRAGMA synchronous=NORMAL")
                conn.execute("CREATE TABLE triples (s TEXT NOT NULL, p TEXT NOT NULL, o TEXT NOT NULL, g INTEGER NOT NULL)")
                conn.execute("CREATE INDEX idx_spo ON triples (s, p, o)")
                conn.execute("CREATE INDEX idx_pos ON triples (p, o, s)")
                conn.execute("CREATE INDEX idx_osp ON triples (o, s, p)")
                preds = ("likes", "plays", "links", "owns")
                t0 = time.perf_counter_ns()
                batch = []
                for i in range(n_rows):
                    s = f"e:{i:08d}"
                    p = preds[i & 3]
                    o = f"e:{(i + 1) % n_rows:08d}" if p == "links" else f"v:{(i * 17) % 1024:04d}"
                    batch.append((s, p, o, 1))
                    if len(batch) >= 5000:
                        conn.executemany("INSERT INTO triples (s, p, o, g) VALUES (?, ?, ?, ?)", batch)
                        batch.clear()
                if batch:
                    conn.executemany("INSERT INTO triples (s, p, o, g) VALUES (?, ?, ?, ?)", batch)
                conn.commit()
                ingest_ms = (time.perf_counter_ns() - t0) / 1e6
                size_bytes = db_bytes(db_path)

                point_sql = "SELECT s, p, o FROM triples WHERE s = ? AND p = ?"
                prefix_sql = "SELECT s, p, o FROM triples WHERE p = ? AND o = ? LIMIT 32"
                twohop_sql = (
                    "SELECT t2.o FROM triples t1 "
                    "JOIN triples t2 ON t2.s = t1.o AND t2.p = 'links' "
                    "WHERE t1.s = ? AND t1.p = 'links' LIMIT 16"
                )
                sample_point = ("e:00000002", "links")
                sample_prefix = ("likes", "v:0000")
                sample_twohop = ("e:00000002",)
                plans = {
                    "point": audit_plan(conn, point_sql, sample_point, f"tier_{n_rows}_point"),
                    "prefix": audit_plan(conn, prefix_sql, sample_prefix, f"tier_{n_rows}_prefix"),
                    "two_hop": audit_plan(conn, twohop_sql, sample_twohop, f"tier_{n_rows}_twohop"),
                }

                # Warmup
                for _ in range(min(25, iters)):
                    conn.execute(point_sql, sample_point).fetchall()
                    conn.execute(prefix_sql, sample_prefix).fetchall()
                    conn.execute(twohop_sql, sample_twohop).fetchall()

                point_us = []
                prefix_us = []
                twohop_us = []
                for _ in range(iters):
                    k = rng.randrange(0, n_rows)
                    sk = f"e:{k:08d}"
                    pk = preds[k & 3]
                    ok = f"v:{(k * 17) % 1024:04d}"
                    t_a = time.perf_counter_ns()
                    conn.execute(point_sql, (sk, pk)).fetchall()
                    point_us.append((time.perf_counter_ns() - t_a) / 1000.0)

                    t_b = time.perf_counter_ns()
                    conn.execute(prefix_sql, ("likes", ok)).fetchall()
                    prefix_us.append((time.perf_counter_ns() - t_b) / 1000.0)

                    lk = (k // 4) * 4 + 2
                    if lk >= n_rows:
                        lk = 2
                    t_c = time.perf_counter_ns()
                    conn.execute(twohop_sql, (f"e:{lk:08d}",)).fetchall()
                    twohop_us.append((time.perf_counter_ns() - t_c) / 1000.0)

                tier_reports.append({
                    "materialized_rows": n_rows,
                    "ingest_ms": round(ingest_ms, 2),
                    "rows_per_sec": round(n_rows / max(ingest_ms / 1000.0, 1e-6), 1),
                    "db_bytes": size_bytes,
                    "bytes_per_row": round(size_bytes / n_rows, 2),
                    "plans": plans,
                    "point_lookup": summarize(point_us),
                    "prefix_scan": summarize(prefix_us),
                    "two_hop_join": summarize(twohop_us),
                })
            finally:
                conn.close()

        # Partitioned N-shard SQLite routing & balance test
        shard_rows = min(max(tiers[0], shards * 50), 20_000)
        conns = []
        counts = [0] * shards
        try:
            for sid in range(shards):
                c = sqlite3.connect(str(Path(tmpdir) / f"shard_{sid:02d}.sqlite3"))
                c.execute("PRAGMA journal_mode=WAL")
                c.execute("CREATE TABLE triples (s TEXT PRIMARY KEY, p TEXT NOT NULL, o TEXT NOT NULL)")
                conns.append(c)
            per_shard = [[] for _ in range(shards)]
            for i in range(shard_rows):
                s = f"s:{i:08d}"
                sid = shard_id(s, shards)
                per_shard[sid].append((s, "tag", f"v:{i % 64:02d}"))
                counts[sid] += 1
            for sid, rows in enumerate(per_shard):
                conns[sid].executemany("INSERT INTO triples (s, p, o) VALUES (?, ?, ?)", rows)
                conns[sid].commit()
            # Verify exact cross-shard total & zero bleed
            total_found = 0
            for sid, c in enumerate(conns):
                got = [r[0] for r in c.execute("SELECT s FROM triples").fetchall()]
                for s in got:
                    if shard_id(s, shards) != sid:
                        raise AssertionError(f"cross-shard bleed in shard {sid} for {s}")
                total_found += len(got)
            if total_found != shard_rows:
                raise AssertionError(f"shard aggregation mismatch: {total_found} != {shard_rows}")
            lookup_us = []
            for _ in range(iters):
                k = rng.randrange(0, shard_rows)
                sk = f"s:{k:08d}"
                sid = shard_id(sk, shards)
                t_a = time.perf_counter_ns()
                row = conns[sid].execute("SELECT o FROM triples WHERE s = ?", (sk,)).fetchone()
                lookup_us.append((time.perf_counter_ns() - t_a) / 1000.0)
                if row is None:
                    raise AssertionError(f"missing routed key {sk} in shard {sid}")
            result["sharding"] = {
                "shards": shards,
                "materialized_rows": shard_rows,
                "min_shard_rows": min(counts),
                "max_shard_rows": max(counts),
                "counts": counts,
                "point_lookup": summarize(lookup_us),
            }
        finally:
            for c in conns:
                c.close()
    result["tiers"] = tier_reports
else:
    raise ValueError(f"unknown mode: {mode}")

print(json.dumps(result), flush=True)
sys.stdin.readline()
"""


def run_worker_in_child(config: dict) -> tuple[dict, dict[str, int | None]]:
    """Run workload in a dedicated child process and measure live VmHWM + wait4 ru_maxrss."""
    proc = subprocess.Popen(
        [sys.executable, "-u", "-c", _CHILD_WORKER_SOURCE],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    assert proc.stdin is not None and proc.stdout is not None and proc.stderr is not None
    if proc.pid == 0 or proc.pid == os.getpid():
        proc.kill()
        raise RuntimeError(f"invalid child pid {proc.pid}")
    try:
        proc.stdin.write(json.dumps(config) + "\n")
        proc.stdin.flush()
        out_line = proc.stdout.readline()
        if not out_line:
            err_text = proc.stderr.read()
            raise RuntimeError(f"child worker exited without output: {err_text}")
        vm_hwm_kib = read_child_vm_hwm_kib(proc.pid)
        proc.stdin.write("EXIT\n")
        proc.stdin.flush()
        proc.stdin.close()
        stderr_rest = proc.stderr.read()
        rc, ru_maxrss_kib = _wait4_ru_maxrss_kib(proc.pid)
        proc.returncode = rc
        if rc != 0:
            raise RuntimeError(f"child worker failed (exit={rc}): {stderr_rest}")
        payload = json.loads(out_line)
        rss = {
            "pid": proc.pid,
            "vm_hwm_kib": vm_hwm_kib,
            "ru_maxrss_kib": ru_maxrss_kib,
        }
        return payload, rss
    except BaseException:
        if proc.poll() is None:
            proc.kill()
            try:
                os.wait4(proc.pid, 0)
            except ChildProcessError:
                pass
        raise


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
    # 1. Strict CLI parser rejection tests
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
        ["--tiers", "100", "--tiers", "200"],
        ["--latency-iters", "0"],
        ["--shards", "0"],
        ["--shards", "512"],
        ["--seed", "-0"],
        ["--seed", "abc"],
        ["--max-rss-mib", "0"],
        ["--allow-100ms-issue", "#0"],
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

    # 2. VmHWM parser & self-PID guard
    assert parse_proc_status_vm_hwm_kib("Name:\tpy\nVmHWM:\t  20480 kB\nVmRSS:\t 1024 kB\n") == 20480
    for bad in [
        "",
        "VmRSS:\t100 kB\n",
        "VmHWM:\t0 kB\n",
        "VmHWM:\t-1 kB\n",
        "VmHWM:\t10 MB\n",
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
    assert not is_valid_issue_ref("https://github.com/evil/code/issues/1")

    # 5. 16-shard routing balance check
    counts = [0] * 16
    for i in range(1600):
        counts[shard_for_subject(f"k:{i:06d}", 16)] += 1
    assert sum(counts) == 1600 and min(counts) > 0 and max(counts) <= 200

    # 6. SQLite WAL + composite index + FTS5 EXPLAIN QUERY PLAN audit
    with tempfile.TemporaryDirectory(prefix="super_e2e_selftest_") as td:
        conn = sqlite3.connect(str(Path(td) / "audit.sqlite3"))
        try:
            conn.execute("PRAGMA journal_mode=WAL")
            conn.execute("CREATE TABLE triples (s TEXT, p TEXT, o TEXT)")
            conn.execute("CREATE INDEX idx_spo ON triples (s, p, o)")
            conn.executemany(
                "INSERT INTO triples VALUES (?, ?, ?)",
                [(f"e:{i}", "p", f"v:{i}") for i in range(200)],
            )
            point_plan = audit_explain_plan(
                conn, "SELECT s, p, o FROM triples WHERE s = ? AND p = ?", ("e:1", "p"), "selftest_point"
            )
            conn.execute("CREATE VIRTUAL TABLE docs_fts USING fts5(body)")
            conn.execute("INSERT INTO docs_fts(body) VALUES ('arcade warehouse tube')")
            fts_plan = audit_explain_plan(
                conn, "SELECT body FROM docs_fts WHERE docs_fts MATCH ?", ("arcade",), "selftest_fts5"
            )
        finally:
            conn.close()

    return {
        "mode": "selftest",
        "ok": True,
        "rss_probe": probe_rss,
        "shard16_min": min(counts),
        "shard16_max": max(counts),
        "sqlite_point_plan": point_plan,
        "sqlite_fts5_plan": fts_plan,
    }


def _parse_positive_int(raw: str, name: str, upper: int | None = None) -> int:
    text = raw.strip()
    if not is_positive_ascii_int_str(text):
        raise argparse.ArgumentTypeError(f"invalid {name} value (expected positive integer): {raw!r}")
    val = int(text, 10)
    if val > _MAX_SAFE_INT or (upper is not None and val > upper):
        raise argparse.ArgumentTypeError(f"{name} out of allowed range: {val}")
    return val


def _parse_tiers(raw: str) -> tuple[int, ...]:
    if not raw or not raw.strip():
        raise argparse.ArgumentTypeError("--tiers requires a non-empty comma-separated list of positive integers")
    parts = [p.strip() for p in raw.split(",")]
    tiers = tuple(_parse_positive_int(p, "--tiers", upper=10_000_000) for p in parts)
    return tiers


def _parse_seed(raw: str) -> int:
    text = raw.strip()
    digits = text[1:] if text.startswith("-") else text
    if not digits or not (digits.isascii() and digits.isdigit()):
        raise argparse.ArgumentTypeError(f"invalid --seed value: {raw!r}")
    val = int(text, 10)
    if text.startswith("-") and val == 0:
        raise argparse.ArgumentTypeError(f"invalid --seed value: {raw!r}")
    if val < -_MAX_SAFE_INT or val > _MAX_SAFE_INT:
        raise argparse.ArgumentTypeError(f"--seed out of safe integer range: {val}")
    return val


def _parse_issue_ref(raw: str) -> str:
    if not is_valid_issue_ref(raw):
        raise argparse.ArgumentTypeError(f"invalid --allow-100ms-issue value: {raw!r}")
    return raw.strip()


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
    p.add_argument("--tiers", action=_SingleStoreAction, type=_parse_tiers, default=None, help="Comma-separated materialized SQLite row counts")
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
    raise SystemExit(main())
