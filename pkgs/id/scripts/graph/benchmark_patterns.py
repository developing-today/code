"""Usage: python3 benchmark_patterns.py (no arguments). Synthetic, temporary data only."""
import argparse
from contextlib import closing
from pathlib import Path
import sqlite3
from statistics import median
import tempfile
import time

from collection import Collection, cid
from match_syntax import parse
from patterns import candidates, explain, match


MAX_COUNT = 10000


def measure(fn, count):
    # Boundary (#23470): fail closed with a clear error instead of
    # leaking TypeError/StatisticsError, and never call fn on bad input.
    # The count is capped (#23539): an unbounded count loops effectively
    # forever, unlike every other boundary input in this package.
    if not callable(fn) or isinstance(count, bool) \
            or not isinstance(count, int) or not 1 <= count <= MAX_COUNT:
        raise ValueError("expected a callable and a positive integer count")
    times = []
    for _ in range(count):
        start = time.perf_counter()
        result = fn()
        times.append(time.perf_counter() - start)
    return result, round(median(times) * 1000, 4)


def benchmark(c):
    # Boundary (#23539): a malformed collection fails closed with
    # ValueError before any work, never AttributeError on c.db.
    # Boundary (#23652): a malformed db -- non-connection, closed
    # connection, or a connection without the collection schema --
    # likewise fails closed before any insert, never leaking
    # AttributeError/sqlite3 errors after partial work.
    if not callable(getattr(c, "insert", None)) \
            or not isinstance(getattr(c, "db", None), sqlite3.Connection):
        raise ValueError("expected a collection with insert and db")
    try:
        schema = {row[0] for row in c.db.execute(
            "SELECT name FROM sqlite_master WHERE name IN "
            "('objects', 'graph_from', 'graph_to', 'graph_relation', "
            "'graph_hash', 'graph_subject')")}
    except sqlite3.Error:
        raise ValueError("expected a collection with insert and db") from None
    if len(schema) != 6:
        raise ValueError("expected a collection with insert and db")
    # Five outgoing and five incoming facts per file. Repeated labels avoid
    # accidentally benchmarking a selective relation instead of adjacency.
    with c.db:
        files = [c.insert(dict(kind="file", hash=cid(str(i).encode()), label=str(i),
                               size=len(str(i)), sources=[], format="bytes"))
                 for i in range(2000)]
        for i, source in enumerate(files):
            for step in range(1, 6):
                c.insert({"kind": "link", "from": source, "to": files[(i + step) % len(files)],
                          "relation": "near", "note": ""})

    pattern = parse(f"MATCH (a)-[e:near]-(b) WHERE a.id='{files[200]}' RETURN e.id")
    statements = [candidates(pattern, reverse) for reverse in (False, True)]

    def select(scan):
        ids = []
        for sql, values in statements:
            if scan:
                sql = sql.replace("FROM objects", "FROM objects NOT INDEXED")
            ids.extend(row[0] for row in c.db.execute(sql, values))
        return sorted(ids)

    def lookup():
        return sorted(row["e.id"] for row in match(c, pattern))

    reference = select(True)
    if len(reference) != 10 or reference != select(False) or reference != lookup():
        raise ValueError("lookup did not recover the ten incident edge IDs")
    for sql, values in statements:
        print("Plan", c.db.execute("EXPLAIN QUERY PLAN " + sql, values).fetchall())
    for name, fn in (("forced scan", lambda: select(True)),
                     ("indexed SQL", lambda: select(False)), ("MATCH", lookup)):
        result, elapsed = measure(fn, 21)
        if result != reference:
            raise ValueError("result changed")
        print(f"Lookup {name} median {elapsed} ms, {len(result)} IDs")
    chain = parse("MATCH (a)-[e:near]->(b)-[f:near]->(c)-[g:near]->(d) "
                  f"WHERE d.id='{files[200]}' RETURN a,b,c LIMIT 1000")

    def paths():
        return sorted((r["a.id"], r["b.id"], r["c.id"]) for r in match(c, chain))

    # Oracle from construction: each predecessor is one to five places
    # earlier. Keep all combinations, including paths with equal endpoints.
    expected = sorted((files[200-i-j-k], files[200-i-j], files[200-i])
                      for i in range(1, 6) for j in range(1, 6) for k in range(1, 6))
    result, elapsed = measure(paths, 21)
    if result != expected:
        raise ValueError("three-hop results differ from the constructed paths")
    print("Path order", [s["edge"] for s in explain(c, chain)])
    print(f"Path three-hop median {elapsed} ms, {len(result)} paths")
    pages = c.db.execute("PRAGMA page_count").fetchone()[0]
    size = c.db.execute("PRAGMA page_size").fetchone()[0]
    print("Database bytes with indexes", pages * size)
    # Delete only the indexes of the temporary synthetic store, then compare
    # occupied pages. Include the primary-key index in both measurements.
    for name in ("graph_from", "graph_to", "graph_relation", "graph_hash", "graph_subject"):
        c.db.execute(f"DROP INDEX {name}")
    print("Pages freed by dropping secondary indexes, bytes",
          c.db.execute("PRAGMA freelist_count").fetchone()[0] * size)


if __name__ == "__main__":
    argparse.ArgumentParser(description=__doc__, allow_abbrev=False).parse_args()
    with tempfile.TemporaryDirectory() as tmp, closing(Collection(Path(tmp) / "example")) as c:
        benchmark(c)
