#!/usr/bin/env python3
"""Paged SQL export of one Cloudflare D1 database through the cf CLI.

This replaces `wrangler d1 export` for the cold-store backup
(developing-today/code#35124 cluster G): cf has no `d1 export`, so the
dump is rebuilt from paginated `cf d1 query` reads, in the sqlite3
`.dump` layout the rest of the pipeline already handles:

    PRAGMA foreign_keys=OFF;
    BEGIN TRANSACTION;
    CREATE TABLE ...; INSERT INTO ... VALUES(...); (per table)
    DELETE FROM sqlite_sequence; INSERT INTO sqlite_sequence ...;
    CREATE INDEX / VIEW / TRIGGER ...;
    COMMIT;

Fidelity rules (the reason this is sound where a naive JSON dump is
not):

- Every cell is rendered by SQLite's own quote() at the source, so the
  escaping/typing oracle is SQLite, not this script. Plain cf JSON is
  lossy — a BLOB comes back as an array of byte ints and the integer
  9007199254740993 comes back as 9007199254740992 (JSON number
  rounding) — so no raw value ever crosses JSON here; only quote()
  literals (TEXT) do. quote() renders blobs as X'..' hex, integers
  exactly, reals shortest-roundtrip, NULL as NULL.
- `_cf_KV` is skipped with a printed notice: the D1 query API refuses
  it outright (SQLITE_AUTH), and D1's own export (what wrangler
  downloads) excludes it too — verified against a live wrangler export
  of fleet-platform on 2026-12-29 (zero `_cf_KV` mentions in a
  1,011,705,199-byte dump). Skipping it here is parity, not a gap.
- A virtual table this layout cannot rebuild (anything but
  external-content FTS5, which is rebuilt from its content table the
  way scripts/paged_dump.py does) is refused with exit 3 instead of
  being written half-right.

Fail-closed rules:

- `COMMIT;` is written only after every table was read to its end.
  Any failure deletes the partial output and exits non-zero, so the
  caller's truncation guard and rebuild never see a short file.
- Each page is retried on its own (transient API 500s happen); a page
  that keeps failing or comes back oversized is retried at half the
  page size before the export gives up.

What it is not: one snapshot. Each page is its own read, so on a
database that is written during the export, tables are read at
slightly different moments. Each table's CREATE is read just before
its rows, so a table's shape always matches its rows. (The wrangler
export this replaces had the same property in practice: it is a
server-side SQL dump of a live database.)

Usage: d1-cf-dump.py --database-id UUID --out PATH [--deadline-seconds N]
Environment:
  CF_BIN                the cf CLI (default: cf)
  D1_CF_DUMP_PAGE_ROWS  positive integer; initial page size (default 5000)
  D1_CF_DUMP_WORKERS    positive integer; tables dumped concurrently
                        (default 4; fragments are assembled in schema
                        order, so the dump layout is unchanged)
Exit: 0 written; 1 failed (cf, network or write error); 2 usage;
3 the schema needs a dump path this exporter does not write.
"""

import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import tempfile
import time

PAGE_ROWS = 5000
WORKERS = 4
# A table whose pages never shorten is refused rather than paged
# forever (the #6622 bound paged_dump.py also carries).
MAX_PAGES = 1_000_000
REQUEST_ATTEMPTS = 6
RETRY_BASE_DELAY_SECONDS = 1.0
# A single cf response bigger than this halves the page size (fat
# rows degrade the export to slower, never to wrong). One row alone
# may still exceed it; a 1-row page is always accepted.
MAX_PAGE_BYTES = 32 * 1024 * 1024
CF_TIMEOUT_SECONDS = 600


class Unsupported(Exception):
    """The schema needs a layout this exporter does not write."""


class ExportError(Exception):
    """The export could not complete."""


class OversizedPageError(ExportError):
    """One page response exceeded MAX_PAGE_BYTES."""


def quote_ident(name):
    return '"' + name.replace('"', '""') + '"'


class CfD1:
    """One statement per cf invocation, each retried on its own."""

    def __init__(self, cf_bin, database_id, deadline, sleep=time.sleep):
        self.cf_bin = cf_bin
        self.database_id = database_id
        self.deadline = deadline
        self.sleep = sleep

    def _run_once(self, mode, sql):
        proc = subprocess.run(
            [self.cf_bin, "d1", mode, self.database_id, "--sql", sql],
            capture_output=True,
            timeout=CF_TIMEOUT_SECONDS,
        )
        if proc.returncode != 0:
            detail = (proc.stdout + proc.stderr).decode("utf-8", "replace")
            # The error body can echo the statement but never a row
            # value; keep it short and name only the statement's start.
            raise ExportError(
                f"cf d1 {mode} failed for statement starting {sql[:60]!r}: "
                f"{detail.strip()[-200:]}"
            )
        if len(proc.stdout) > MAX_PAGE_BYTES:
            raise OversizedPageError(
                f"cf d1 {mode} returned {len(proc.stdout)} bytes "
                f"for statement starting {sql[:60]!r}"
            )
        try:
            payload = json.loads(proc.stdout.decode("utf-8"))
        except (ValueError, UnicodeDecodeError) as exc:
            raise ExportError(f"cf d1 {mode} returned unparseable output: {exc}")
        if (
            not isinstance(payload, list)
            or not payload
            or payload[0].get("success") is not True
        ):
            raise ExportError(
                f"cf d1 {mode} reported failure for statement starting {sql[:60]!r}"
            )
        return payload[0]["results"]

    def _run(self, mode, sql, attempts=REQUEST_ATTEMPTS):
        last = None
        for attempt in range(attempts):
            if time.monotonic() >= self.deadline:
                break
            try:
                return self._run_once(mode, sql)
            except OversizedPageError:
                raise
            except (ExportError, subprocess.TimeoutExpired, OSError) as exc:
                last = exc
            if attempt + 1 < attempts:
                self.sleep(min(RETRY_BASE_DELAY_SECONDS * 2**attempt, 30))
        raise ExportError(
            f"cf d1 {mode} kept failing ({last or 'deadline reached'}) "
            f"for statement starting {sql[:60]!r}"
        )

    def query(self, sql, attempts=REQUEST_ATTEMPTS):
        """cf d1 query: results as a list of row objects."""
        return self._run("query", sql, attempts)

    def columns(self, table):
        """Column names of `table`, in table order, via cf d1 raw."""
        results = self._run("raw", f"SELECT * FROM {quote_ident(table)} LIMIT 0")
        cols = results.get("columns") if isinstance(results, dict) else None
        if not cols:
            raise ExportError(f"table {table!r} reports no columns")
        return cols


def is_external_fts5(sql):
    """Return whether this is FTS5 with a non-empty external content table."""
    text = sql or ""
    return bool(
        re.search(r"\bCREATE\s+VIRTUAL\s+TABLE\b", text, re.IGNORECASE)
        and re.search(r"\bUSING\s+fts5\s*\(", text, re.IGNORECASE)
        and re.search(r"\bcontent\s*=\s*(['\"])[^'\"]+\1", text, re.IGNORECASE)
    )


def fts5_shadow_tables(schema):
    """Names of FTS5 implementation tables rebuilt by the module itself."""
    suffixes = ("config", "content", "data", "docsize", "idx", "stat")
    names = set()
    for kind, name, _table, sql in schema:
        if kind == "table" and is_external_fts5(sql):
            names.update(f"{name}_{suffix}" for suffix in suffixes)
    return names


def is_internal(name):
    return name.lower().startswith("sqlite_")


# D1-internal storage: unreadable through the query API (SQLITE_AUTH)
# and excluded from D1's own export. Skipped explicitly, never silently.
API_EXCLUDED_TABLES = {"_cf_kv"}


def is_api_excluded(name):
    return name.lower() in API_EXCLUDED_TABLES


def read_schema(client):
    rows = client.query(
        "SELECT type, name, tbl_name, sql FROM sqlite_master "
        "WHERE sql IS NOT NULL ORDER BY rowid"
    )
    schema = [
        (row["type"], row["name"], row["tbl_name"], row["sql"]) for row in rows
    ]
    for kind, name, _tbl, sql in schema:
        text = (sql or "").lstrip().upper()
        if kind == "table" and text.startswith("CREATE VIRTUAL TABLE"):
            if not is_external_fts5(sql):
                raise Unsupported(f"virtual table {name!r}")
    return schema


def table_sql(client, name):
    """The table's CREATE read now, just before its rows (the source
    is live; an opening capture can miss a column added since)."""
    rows = client.query(
        "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = '"
        + name.replace("'", "''")
        + "'"
    )
    if not rows or rows[0]["sql"] is None:
        raise ExportError(f"table {name!r} disappeared during the export")
    return rows[0]["sql"]


def table_rows(client, name, page_rows):
    """Yield each row of `name` as a tuple of quote() literals."""
    table = quote_ident(name)
    cols = client.columns(name)
    quoted = ", ".join(
        f"quote({quote_ident(c)}) AS {quote_ident(c)}" for c in cols
    )

    def fetch_page(build_sql):
        """Run one page query, halving this table's page size on an
        oversized response; returns (rows, page_rows_now)."""
        nonlocal page_rows
        while True:
            try:
                return client.query(build_sql(page_rows)), page_rows
            except OversizedPageError:
                if page_rows <= 1:
                    raise
                page_rows = max(1, page_rows // 2)

    # Keyset pagination on _rowid_ where the table has one. The probe
    # is single-attempt: a WITHOUT ROWID table refuses _rowid_
    # outright, and that refusal is the signal, not a failure.
    by_rowid = True
    try:
        client.query(f"SELECT _rowid_ FROM {table} LIMIT 1", attempts=1)
    except ExportError:
        by_rowid = False
    if by_rowid:
        last_rowid = None
        for _page in range(MAX_PAGES):
            if last_rowid is None:
                sql = (
                    f"SELECT quote(_rowid_) AS __rowid_q, {quoted} FROM {table} "
                    f"ORDER BY _rowid_ LIMIT {{}}"
                )
            else:
                sql = (
                    f"SELECT quote(_rowid_) AS __rowid_q, {quoted} FROM {table} "
                    f"WHERE _rowid_ > {last_rowid} ORDER BY _rowid_ LIMIT {{}}"
                )
            rows, page_rows = fetch_page(lambda limit, s=sql: s.format(limit))
            for row in rows:
                yield tuple(row[c] for c in cols)
            if len(rows) < page_rows:
                return
            last_rowid = int(rows[-1]["__rowid_q"])
        raise ExportError(f"table {name!r} exceeded {MAX_PAGES} pages")
    order = ", ".join(quote_ident(c) for c in cols)
    offset = 0
    for _page in range(MAX_PAGES):
        rows, page_rows = fetch_page(
            lambda limit: (
                f"SELECT {quoted} FROM {table} "
                f"ORDER BY {order} LIMIT {limit} OFFSET {offset}"
            )
        )
        for row in rows:
            yield tuple(row[c] for c in cols)
        if len(rows) < page_rows:
            return
        offset += len(rows)
    raise ExportError(f"table {name!r} exceeded {MAX_PAGES} pages")


def dump_table(client, name, page_rows, frag_path):
    """Write one table's CREATE + INSERTs to `frag_path`;
    returns (row count, create had AUTOINCREMENT)."""
    create = table_sql(client, name)
    count = 0
    with open(frag_path, "x", encoding="utf-8") as frag:
        frag.write(create.rstrip().rstrip(";") + ";\n")
        for row in table_rows(client, name, page_rows):
            if any(cell is None for cell in row):
                raise ExportError(f"table {name!r}: quote() returned no literal")
            frag.write(
                f"INSERT INTO {quote_ident(name)} VALUES(" + ",".join(row) + ");\n"
            )
            count += 1
    print(f"d1-cf-dump: {name}: {count} row(s)", flush=True)
    return count, "AUTOINCREMENT" in create.upper()


def write_dump(client_factory, out_path, page_rows, workers):
    """Write the whole dump to `out_path`; returns row counts.

    Tables are dumped concurrently (each to its own fragment) and
    assembled in schema order; any table failure aborts the export
    before `out_path` is created, so a partial dump never lands.
    """
    client = client_factory()
    schema = read_schema(client)
    fts5_tables = [
        (name, sql)
        for kind, name, _table, sql in schema
        if kind == "table" and is_external_fts5(sql)
    ]
    fts5_shadows = fts5_shadow_tables(schema)
    jobs = []
    has_sequence = False
    for kind, name, _tbl, _sql in schema:
        if kind != "table":
            continue
        if is_api_excluded(name):
            print(
                f"d1-cf-dump: skipping {name}: D1-internal table, "
                "excluded from D1 exports and unreadable via the query API",
                flush=True,
            )
            continue
        if name in fts5_shadows or any(
            name == fts_name for fts_name, _sql in fts5_tables
        ):
            # FTS5 creates its shadow tables from the virtual-table DDL.
            # External-content indexes are rebuilt from their content
            # table after all ordinary table rows have been restored.
            continue
        if name.lower() == "sqlite_sequence":
            has_sequence = True
            continue
        if is_internal(name):
            # sqlite_stat* and the like: statistics, rebuilt by ANALYZE.
            continue
        jobs.append(name)
    frag_dir = tempfile.mkdtemp(
        prefix=".d1-cf-dump-", dir=os.path.dirname(os.path.abspath(out_path))
    )
    try:
        results = {}
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            futures = {
                pool.submit(
                    dump_table,
                    client_factory(),
                    name,
                    page_rows,
                    os.path.join(frag_dir, f"{idx:04d}.sql"),
                ): (idx, name)
                for idx, name in enumerate(jobs)
            }
            for future in concurrent.futures.as_completed(futures):
                idx, name = futures[future]
                results[idx] = (name, *future.result())
        counts = {}
        has_autoincrement = False
        with open(out_path, "x", encoding="utf-8") as out:
            out.write("PRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;\n")
            for idx in range(len(jobs)):
                name, count, autoinc = results[idx]
                counts[name] = count
                has_autoincrement = has_autoincrement or autoinc
                with open(
                    os.path.join(frag_dir, f"{idx:04d}.sql"), encoding="utf-8"
                ) as frag:
                    for line in frag:
                        out.write(line)
            if has_sequence and has_autoincrement:
                rows = client.query(
                    "SELECT quote(name) AS n, quote(seq) AS s FROM sqlite_sequence"
                )
                out.write("DELETE FROM sqlite_sequence;\n")
                for row in rows:
                    out.write(
                        f"INSERT INTO sqlite_sequence VALUES({row['n']},{row['s']});\n"
                    )
            for name, sql in fts5_tables:
                out.write(sql.rstrip().rstrip(";") + ";\n")
                quoted = quote_ident(name)
                out.write(f"INSERT INTO {quoted}({quoted}) VALUES('rebuild');\n")
            for kind, name, tbl, sql in schema:
                if kind in ("index", "view", "trigger") and not is_internal(name):
                    if is_api_excluded(tbl) or is_api_excluded(name):
                        continue
                    out.write(sql.rstrip().rstrip(";") + ";\n")
            out.write("COMMIT;\n")
        return counts
    finally:
        for entry in os.listdir(frag_dir):
            _remove(os.path.join(frag_dir, entry))
        os.rmdir(frag_dir)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--database-id", required=True, help="the D1 database UUID")
    parser.add_argument("--out", required=True, help="where to write the dump")
    parser.add_argument("--deadline-seconds", type=int, default=3600)
    args = parser.parse_args(argv)
    configured_page_rows = os.environ.get("D1_CF_DUMP_PAGE_ROWS")
    page_rows = PAGE_ROWS
    if configured_page_rows is not None:
        if not configured_page_rows or any(
            char < "0" or char > "9" for char in configured_page_rows
        ):
            print(
                "d1-cf-dump: D1_CF_DUMP_PAGE_ROWS must be a positive integer",
                file=sys.stderr,
            )
            return 2
        page_rows = int(configured_page_rows)
        if page_rows < 1:
            print(
                "d1-cf-dump: D1_CF_DUMP_PAGE_ROWS must be a positive integer",
                file=sys.stderr,
            )
            return 2
    configured_workers = os.environ.get("D1_CF_DUMP_WORKERS")
    workers = WORKERS
    if configured_workers is not None:
        if not configured_workers or any(
            char < "0" or char > "9" for char in configured_workers
        ):
            print(
                "d1-cf-dump: D1_CF_DUMP_WORKERS must be a positive integer",
                file=sys.stderr,
            )
            return 2
        workers = int(configured_workers)
        if workers < 1:
            print(
                "d1-cf-dump: D1_CF_DUMP_WORKERS must be a positive integer",
                file=sys.stderr,
            )
            return 2
    if os.path.lexists(args.out):
        print(
            "d1-cf-dump: refusing to overwrite an existing output path",
            file=sys.stderr,
        )
        return 2
    deadline = time.monotonic() + max(1, args.deadline_seconds)

    def client_factory():
        return CfD1(os.environ.get("CF_BIN", "cf"), args.database_id, deadline)

    try:
        counts = write_dump(client_factory, args.out, page_rows, workers)
    except Unsupported as exc:
        _remove(args.out)
        print(f"d1-cf-dump: needs another dump path: {exc}", file=sys.stderr)
        return 3
    except (ExportError, OSError) as exc:
        _remove(args.out)
        print(f"d1-cf-dump: export failed: {exc}", file=sys.stderr)
        return 1
    total = sum(counts.values())
    print(f"d1-cf-dump: wrote {len(counts)} table(s), {total} row(s)")
    return 0


def _remove(path):
    try:
        os.unlink(path)
    except FileNotFoundError:
        pass


if __name__ == "__main__":
    sys.exit(main())
