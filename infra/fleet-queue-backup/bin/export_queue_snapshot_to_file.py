#!/usr/bin/env python3
"""Verified file backup of the live Fleet Queue (no D1 imports)."""

import argparse
import gzip
import hashlib
import json
import os
from datetime import datetime, timezone
from pathlib import Path
import sqlite3

import fq_common


def verify(path, counts, exported_at, scratch, *, meta_table=fq_common.META_TABLE):
    with sqlite3.connect(scratch) as db:
        db.execute("PRAGMA foreign_keys = ON")
        db.execute("PRAGMA trusted_schema = OFF")
        with gzip.open(path, "rt", encoding="utf-8") as archive:
            # Keep deferred foreign keys deferred until the complete dump is loaded.
            db.executescript("BEGIN;\n" + archive.read() + "\nCOMMIT;")
        if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
            raise RuntimeError("scratch restore integrity check failed")
        if db.execute("PRAGMA foreign_key_check").fetchone() is not None:
            raise RuntimeError("scratch restore foreign-key check failed")
        restored = {
            name: db.execute(
                'SELECT count(*) FROM "' + name.replace('"', '""') + '"'
            ).fetchone()[0]
            for name in counts
        }
        meta = db.execute(
            'SELECT value FROM "' + meta_table.replace('"', '""') + '" WHERE key = ?',
            ("export",),
        ).fetchone()
        if (
            restored != counts
            or not meta
            or json.loads(meta[0])
            != {
                "exported_at": exported_at,
                "counts": counts,
            }
        ):
            raise RuntimeError("scratch restore did not match the emitted manifest")


def snapshot(source, output, exported_at, *, retired_source_id=None):
    if retired_source_id is None:
        dump, counts, _ = fq_common.build_dump(source, exported_at)
        meta_table = fq_common.META_TABLE
    else:
        dump, counts, _ = fq_common.build_dump(
            source, exported_at, retired_archive=True
        )
        meta_table = fq_common.RETIRED_ARCHIVE_META_TABLE
        if (
            fq_common.META_TABLE not in counts
            or sum(name.startswith("__turso_internal_seq_") for name in counts) < 2
        ):
            raise RuntimeError(
                "expected retired provenance and legacy sequence tables are absent"
            )
    required = {"tasks", "leases", "events"}
    if not required.issubset(counts) or counts["tasks"] == 0:
        raise RuntimeError("incomplete Fleet queue snapshot")
    archive = output / "queue.sql.gz"
    with (
        archive.open("xb") as out,
        gzip.GzipFile(
            filename="", fileobj=out, mode="wb", compresslevel=5, mtime=0
        ) as gz,
    ):
        for offset in range(0, len(dump), 1024 * 1024):
            gz.write(dump[offset : offset + 1024 * 1024].encode("utf-8"))
    del dump
    scratch = output / "restore.sqlite3"
    try:
        verify(archive, counts, exported_at, scratch, meta_table=meta_table)
    finally:
        scratch.unlink(missing_ok=True)
    with archive.open("rb") as f:
        sha256 = hashlib.file_digest(f, "sha256").hexdigest()
    record = {
        "format": 1,
        "source": fq_common.LIVE_D1_NAME,
        "exported_at": exported_at,
        "archive": archive.name,
        "archive_bytes": archive.stat().st_size,
        "sha256": sha256,
        "tables": counts,
    }
    if retired_source_id is not None:
        record.update(
            source="fleet-queue-backup",
            source_database_id=retired_source_id,
            archive_scope="retired-d1",
            restore_meta_table=meta_table,
        )
    with (output / "verified.json").open("x", encoding="utf-8") as f:
        json.dump(record, f, sort_keys=True)
        f.write("\n")
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(mode=0o700)
    d1 = fq_common.D1Client(
        os.environ["CLOUDFLARE_API_TOKEN"], os.environ["CLOUDFLARE_ACCOUNT_ID"]
    )
    live = d1.find_database(fq_common.LIVE_D1_NAME)
    if live is None:
        raise RuntimeError("live Fleet queue database not found")
    result = snapshot(
        fq_common.D1SourceClient(d1, live["uuid"]),
        args.output,
        datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    )
    print(
        f"SQLite restore verified: {len(result['tables'])} tables, "
        f"{sum(result['tables'].values())} rows, {result['archive_bytes']} compressed bytes"
    )


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        # Database and provider errors can contain SQL payload or URLs.
        raise SystemExit(
            f"Fleet queue snapshot failed ({type(exc).__name__}); no backup published"
        ) from None
