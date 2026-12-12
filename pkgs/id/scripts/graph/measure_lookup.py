#!/usr/bin/env python3
"""Measure fresh-process ID lookups in a disposable indexed graph.

Reports include CLI and SQLite startup on a warm OS cache. Timings are
observations, never correctness thresholds. Requires the graph companion
dependencies. Pass a built ID binary and optionally --edges 1000000.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
from statistics import median
import subprocess
import tempfile
from time import perf_counter

from blake3 import blake3


def measure(binary, root, count):
    store = root / "graph"

    def run(*args):
        result = subprocess.run(
            [binary, "--data-dir", root / "device", "graph", "--store", store, *args],
            cwd=root, text=True, check=True, capture_output=True,
            stdin=subprocess.DEVNULL, timeout=60)
        return result.stdout.strip()

    source = root / "sample"
    source.write_bytes(b"sample")
    a, b = (run("add", source, "--label", name) for name in ("A", "B"))
    rare = run("link", a, "rare", b)
    first = None

    def records():
        nonlocal first
        for i in range(count):
            item = dict(kind="link", relation="popular", note=str(i), to=b)
            item["from"] = a
            data = json.dumps(item, sort_keys=True, separators=(",", ":")).encode()
            key = "content/raw-blake3-256." + blake3(data).hexdigest()
            if first is None or key < first:
                first = key
            yield key, data

    with closing(sqlite3.connect(store / "graph.sqlite3")) as db, db:
        db.executemany("INSERT INTO objects(id,descriptor) VALUES(?,?)", records())

    report = {"popular_edges": count, "rare_edges": 1, "processes_per_query": 7}
    for relation, expected in (("popular", first), ("rare", rare)):
        pattern = f"MATCH (a)-[e:{relation}]->(b) RETURN e LIMIT 1"
        timings = []
        for _ in range(7):
            start = perf_counter()
            answer = run("match", pattern)
            timings.append(1000 * (perf_counter() - start))
            # Oracle: the smallest BLAKE3 descriptor ID, computed while
            # generating the fixture without reading the graph index.
            if json.loads(answer) != [{"e": expected}]:
                raise AssertionError(f"unexpected {relation} answer {answer!r}")
        report[f"{relation}_median_ms"] = round(median(timings), 2)
    print("Graph lookup measurement", json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--edges", type=int, default=100001)
    opts = parser.parse_args()
    if not 1 <= opts.edges <= 1000000:
        parser.error("--edges must be between 1 and 1000000")
    exe = opts.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as directory:
        measure(exe, Path(directory), opts.edges)
