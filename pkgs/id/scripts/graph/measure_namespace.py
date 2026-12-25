#!/usr/bin/env python3
"""Measure SQLite owner/path index seeks, independently of cryptographic costs.

The large fixture is a disposable covering directory of short synthetic keys.
It does not contain graph payloads or signatures. A separate small fixture
checks the same seeks against the production descriptor BLOB schema.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
from statistics import median
import tempfile
from time import perf_counter


def selects(real):
    # Mirror the component seeks in src/graph/names.rs. The prefix itself
    # and the slash range are disjoint, even with siblings like 123-old.
    if real:
        outer = "json_extract(CAST(descriptor AS TEXT), '$.value')"

        def claim(key):
            return (f"CASE WHEN json_valid({outer}) THEN "
                    f"json_extract({outer}, '$.claim.{key}') END")

        path = claim("path")
        base = f"""SELECT id,descriptor,{path} AS claimed_path FROM objects
            WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
            AND json_extract(CAST(descriptor AS TEXT), '$.key') GLOB 'id.name.v1.*'
            AND {claim("owner")}=?1"""
    else:
        path = "path"
        base = "SELECT id,path AS claimed_path FROM directory WHERE owner=?1"
    span = f"{base} AND {path}>?2 AND {path}<?3"
    ordered = " ORDER BY claimed_path"
    return {
        "exact": f"{base} AND {path}=?2",
        "prefix": f"{base} AND {path}>=?4 AND {path}<=?4 UNION ALL {span}{ordered}",
        "resume": span + ordered + " LIMIT 32",
        "owner": f"{base} AND {path}>?2{ordered} LIMIT 32",
    }


def measure(db, owner, prefix, real):
    # Oracle: one exact parent and 999 descendants in binary order. The
    # exclusive resume cursor must start at 501 and return exactly 32 rows.
    paths = [prefix] + [f"{prefix}/{i:03}" for i in range(1, 1000)]
    args = {
        "exact": ((owner, paths[740]), [paths[740]]),
        "prefix": ((owner, prefix + "/", prefix + "0", prefix), paths),
        "resume": ((owner, paths[500], prefix + "0"), paths[501:533]),
        "owner": ((owner, paths[500]), paths[501:533]),
    }
    index = "graph_name_area" if real else "PRIMARY KEY"
    report = {}
    for case, sql in selects(real).items():
        params, expected = args[case]
        plan = " ".join(row[3] for row in db.execute("EXPLAIN QUERY PLAN " + sql, params))
        searches = 2 if case == "prefix" else 1
        if (plan.count("SEARCH ") < searches or plan.count(index) < searches
                or "TEMP B-TREE" in plan or "SCAN " in plan):
            raise AssertionError(f"{case} did not use ordered seeks: {plan}")
        timings = []
        for iteration in range(8):
            start = perf_counter()
            rows = db.execute(sql, params).fetchall()
            elapsed = 1_000_000 * (perf_counter() - start)
            if [row[-1] for row in rows] != expected:
                raise AssertionError(f"{case} returned incorrect paths")
            if iteration:
                timings.append(elapsed)
        report[case + "_median_us"] = round(median(timings), 2)
    return report


def schema_check():
    schema = Path(__file__).resolve().parents[2] / "src" / "graph" / "schema.sql"
    owner = "ab" * 32
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(schema.read_text(encoding="utf-8"))
        # Synthetic outer descriptors with nested JSON in the string value.
        # The signer and digest verifier are exercised by the Rust tests.
        paths = ["123"] + [f"123/{i:03}" for i in range(1, 1000)]
        paths.extend(["123-old", "1230", "123/740", "123/740"])
        for i, path in enumerate(paths):
            who = "cd" * 32 if i == 1002 else owner
            target = "content/raw-blake3-256." + "00" * 32
            claim = dict(owner=who, path=path, generation=1, issued=1, target=target)
            value = json.dumps(dict(claim=claim, signature="00" * 64))
            descriptor = dict(kind="property", subject=target,
                              key=f"id.name.v1.{who[:32]}.{i:064x}",
                              value=value if i != 1003 else "malformed nested JSON")
            raw = json.dumps(descriptor, sort_keys=True, separators=(",", ":")).encode()
            db.execute("INSERT INTO objects VALUES (?,?)", (f"fixture-{i}", raw))
        measure(db, owner, "123", True)
    print("Verified production graph_name_area seeks on 1004 synthetic descriptor BLOBs", flush=True)


def benchmark(count):
    schema_check()
    buckets = count // 100_000
    with tempfile.TemporaryDirectory() as tmp, closing(
            sqlite3.connect(Path(tmp) / "keys.sqlite3")) as db:
        # The database is new and disposable. No durability or ingestion
        # throughput claim follows from this sorted, journal-free setup.
        db.executescript("""
            PRAGMA page_size=8192;
            PRAGMA journal_mode=OFF;
            PRAGMA synchronous=OFF;
            PRAGMA cache_size=-65536;
            CREATE TABLE directory(
                owner TEXT NOT NULL, path TEXT NOT NULL, id INTEGER NOT NULL,
                PRIMARY KEY(owner,path,id)
            ) WITHOUT ROWID;
            CREATE TEMP TABLE owners(n INTEGER PRIMARY KEY,code TEXT);
            CREATE TEMP TABLE prefixes(n INTEGER PRIMARY KEY,code TEXT);
            CREATE TEMP TABLE suffixes(n INTEGER PRIMARY KEY,code TEXT);
        """)
        db.executemany("INSERT INTO owners VALUES (?,?)", ((i, f"{i:02}") for i in range(100)))
        db.executemany("INSERT INTO prefixes VALUES (?,?)", ((i, f"{i:03}") for i in range(buckets)))
        db.executemany("INSERT INTO suffixes VALUES (?,?)",
                       ((i, f"/{i:03}" if i else "") for i in range(1000)))
        db.commit()
        start = perf_counter()
        # CROSS JOIN fixes loop order. One SQL statement generates all rows
        # without a Python loop per key or a large intermediate sort.
        db.execute("""
            INSERT INTO directory
            SELECT o.code, p.code || s.code, (o.n * ? + p.n) * 1000 + s.n
            FROM owners o CROSS JOIN prefixes p CROSS JOIN suffixes s
        """, (buckets,))
        db.commit()
        if db.execute("SELECT changes()").fetchone()[0] != count:
            raise AssertionError("incomplete key fixture")
        report = {"synthetic_keys": count, "owners": 100, "repetitions": 7,
                  "fixture_seconds": round(perf_counter() - start, 2),
                  "sqlite_bytes": (Path(tmp) / "keys.sqlite3").stat().st_size}
        report.update(measure(db, "56", f"{buckets // 2:03}", False))
        print("SQLite synthetic namespace directory", json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--keys", type=int, default=100_000,
                        choices=(100_000, 1_000_000, 10_000_000, 100_000_000))
    benchmark(parser.parse_args().keys)
