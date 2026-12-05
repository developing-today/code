#!/usr/bin/env python3
"""Paged SQL export of one libsql database over its HTTP API (#19455).

export-turso.sh downloads each database's dump from its own libsql
`/dump` endpoint: one long HTTP response. When the server cuts that
stream (curl 18, seen on every retry of fleet-queue on 2026-12-03 and
on atlas in #13115), no amount of retrying the same request helps.
This script is the fallback: it reads the same database through the
libsql HTTP pipeline API (`POST <base>/v2/pipeline`) one bounded page
at a time, retries each page on its own, and writes a dump in the
sqlite3 `.dump` layout the rest of the pipeline already handles:

    PRAGMA foreign_keys=OFF;
    BEGIN TRANSACTION;
    CREATE TABLE ...; INSERT INTO ... VALUES(...); (per table)
    DELETE FROM sqlite_sequence; INSERT INTO sqlite_sequence ...;
    CREATE INDEX / VIEW / TRIGGER ...;
    COMMIT;

Every cell is rendered by SQLite's own quote() at the source, so the
escaping oracle is SQLite, not this script.

Fail-closed rules:
- `COMMIT;` is written only after every table was read to its end.
  Any failure deletes the partial output and exits non-zero, so the
  caller's truncation guard and rebuild never see a short file.
- External-content FTS5 tables are emitted without their module-owned
  shadow tables, then rebuilt from the exported content table. The later
  vector-index filter records libsql vector-index statements for restore.
- libsql vector-index shadow tables and their metadata are omitted; the
  vectors remain, and the recorded index statement rebuilds this derived data.
- A virtual-table module this layout cannot rebuild (including contentless
  FTS5) is refused with exit 3 instead of being written half-right. Those
  databases keep the `/dump` path.

What it is not: one snapshot. Each page is its own read, so on a
database that is written during the export, tables are read at
slightly different moments. Each table's CREATE is read just before
its rows, so a table's shape always matches its rows.

The database token is read from the first line of stdin, never from
argv or the environment, and is never printed.

Usage: paged_dump.py --base URL --out PATH [--deadline-seconds N]
Optional environment: TURSO_PAGED_PAGE_ROWS (positive integer; default 500).
Exit: 0 written; 1 failed (network, server or write error); 2 usage;
3 the schema needs the `/dump` path.
"""

import argparse
import http.client
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request

PAGE_ROWS = 500
# A table whose pages never shorten is refused rather than paged
# forever (the #6622 bound fq_common.py also carries).
MAX_PAGES = 1_000_000
REQUEST_TIMEOUT_SECONDS = 60
REQUEST_ATTEMPTS = 6
RETRY_BASE_DELAY_SECONDS = 1.0


class Unsupported(Exception):
    """The schema needs a layout this exporter does not write."""


class ExportError(Exception):
    """The export could not complete."""


class IncompletePageError(ExportError):
    """A pipeline page response remained truncated after transport retries."""


class LibsqlHttp:
    """One statement per pipeline request, each retried on its own."""

    def __init__(self, base, token, deadline, sleep=time.sleep):
        self.url = base.rstrip("/") + "/v2/pipeline"
        self.token = token
        self.deadline = deadline
        self.sleep = sleep

    def execute(self, sql, args=()):
        stmt = {"sql": sql}
        if args:
            stmt["args"] = [_hrana_arg(a) for a in args]
        body = json.dumps(
            {"requests": [{"type": "execute", "stmt": stmt}, {"type": "close"}]}
        ).encode("utf-8")
        last = None
        last_exception = None
        for attempt in range(REQUEST_ATTEMPTS):
            if time.monotonic() >= self.deadline:
                break
            try:
                data = self._post(body)
            except urllib.error.HTTPError as exc:
                # A 4xx other than 429 is the server refusing the
                # request itself; repeating it changes nothing.
                if exc.code < 500 and exc.code != 429:
                    raise ExportError(
                        f"HTTP {exc.code} from the pipeline API"
                    ) from None
                last = f"HTTP {exc.code}"
                last_exception = exc
            except (
                urllib.error.URLError,
                OSError,
                ValueError,
                http.client.HTTPException,
            ) as exc:
                last = type(exc).__name__
                last_exception = exc
            else:
                return _result(data, sql)
            if attempt + 1 < REQUEST_ATTEMPTS:
                self.sleep(min(RETRY_BASE_DELAY_SECONDS * 2**attempt, 30))
        if isinstance(last_exception, http.client.IncompleteRead):
            raise IncompletePageError(
                "pipeline page response kept truncating"
            ) from None
        raise ExportError(
            f"pipeline request kept failing ({last or 'deadline reached'})"
        )

    def _post(self, body):
        request = urllib.request.Request(
            self.url,
            data=body,
            method="POST",
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
        )
        timeout = max(
            1.0, min(REQUEST_TIMEOUT_SECONDS, self.deadline - time.monotonic())
        )
        with urllib.request.urlopen(request, timeout=timeout) as response:
            return json.loads(response.read().decode("utf-8"))


def _hrana_arg(value):
    if value is None:
        return {"type": "null"}
    if isinstance(value, bool):
        raise TypeError("bool is not a SQL value here")
    if isinstance(value, int):
        return {"type": "integer", "value": str(value)}
    if isinstance(value, float):
        return {"type": "float", "value": value}
    return {"type": "text", "value": str(value)}


def _cell(cell):
    kind = cell.get("type")
    if kind == "null":
        return None
    if kind == "integer":
        return int(cell["value"])
    if kind == "float":
        return float(cell["value"])
    if kind == "text":
        return cell["value"]
    raise ExportError(f"unexpected {kind!r} cell (every exported cell is quote() text)")


def _result(data, sql):
    results = data.get("results") or []
    if not results or results[0].get("type") != "ok":
        # The error body can echo the statement but never a row value;
        # keep it short and name only the statement's start.
        raise ExportError(f"statement refused: {sql[:60]!r}")
    result = results[0]["response"]["result"]
    cols = [c.get("name") for c in result.get("cols", [])]
    rows = [tuple(_cell(cell) for cell in row) for row in result.get("rows", [])]
    return cols, rows


def quote_ident(name):
    return '"' + name.replace('"', '""') + '"'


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


def is_libsql_vector_index(sql):
    return "LIBSQL_VECTOR_IDX" in "".join((sql or "").upper().split())


def vector_index_shadow_tables(schema):
    """Libsql vector shadows are derived from the base vectors and index SQL."""
    index_names = {
        name
        for kind, name, _table, sql in schema
        if kind == "index" and is_libsql_vector_index(sql)
    }
    if not index_names:
        return set(), set()
    return {f"{name}_shadow" for name in index_names}, {"libsql_vector_meta_shadow"}


def read_schema(client):
    _cols, rows = client.execute(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema "
        "WHERE sql IS NOT NULL ORDER BY rowid"
    )
    for kind, name, _tbl, sql in rows:
        text = (sql or "").lstrip().upper()
        if kind == "table" and text.startswith("CREATE VIRTUAL TABLE"):
            if not is_external_fts5(sql):
                raise Unsupported(f"virtual table {name!r}")
        # The downstream vector_index_dump.py filter records the exact
        # CREATE INDEX statement and the module's ordinary shadow tables
        # are exported like the rest of the schema.
    return rows


def is_internal(name):
    return name.lower().startswith("sqlite_")


def table_sql(client, name):
    """The table's CREATE read now, just before its rows (the source
    is live; an opening capture can miss a column added since)."""
    _cols, rows = client.execute(
        "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?", (name,)
    )
    if not rows or rows[0][0] is None:
        raise ExportError(f"table {name!r} disappeared during the export")
    return rows[0][0]


def table_rows(client, name):
    """Yield each row of `name` as a tuple of quote() literals."""
    table = quote_ident(name)
    cols, _ = client.execute(f"SELECT * FROM {table} LIMIT 0")
    if not cols:
        raise ExportError(f"table {name!r} reports no columns")
    quoted = ", ".join(f"quote({quote_ident(c)})" for c in cols)
    page_rows = PAGE_ROWS

    def fetch_page(query, args=()):
        nonlocal page_rows
        while True:
            try:
                return client.execute(query(page_rows), args)
            except IncompletePageError:
                if page_rows <= 1:
                    raise
                page_rows = max(1, page_rows // 2)

    by_rowid = not any(c.lower() in ("_rowid_", "rowid", "oid") for c in cols)
    if by_rowid:
        try:
            _c, rows = fetch_page(
                lambda limit: (
                    f"SELECT _rowid_, {quoted} FROM {table} "
                    f"ORDER BY _rowid_ LIMIT {limit}"
                )
            )
        except IncompletePageError:
            raise
        except ExportError:
            # WITHOUT ROWID: the source refuses _rowid_ outright.
            by_rowid = False
    if by_rowid:
        for _page in range(MAX_PAGES):
            for row in rows:
                yield row[1:]
            if len(rows) < page_rows:
                return
            last_rowid = rows[-1][0]
            _c, rows = fetch_page(
                lambda limit: (
                    f"SELECT _rowid_, {quoted} FROM {table} "
                    f"WHERE _rowid_ > ? ORDER BY _rowid_ LIMIT {limit}"
                ),
                (last_rowid,),
            )
        raise ExportError(f"table {name!r} exceeded {MAX_PAGES} pages")
    offset = 0
    for _page in range(MAX_PAGES):
        _c, rows = fetch_page(
            lambda limit: f"SELECT {quoted} FROM {table} LIMIT {limit} OFFSET {offset}"
        )
        yield from rows
        if len(rows) < page_rows:
            return
        offset += len(rows)
    raise ExportError(f"table {name!r} exceeded {MAX_PAGES} pages")


def write_dump(client, out):
    """Write the whole dump to `out` (a text file); returns row counts."""
    schema = read_schema(client)
    counts = {}
    fts5_tables = [
        (name, sql)
        for kind, name, _table, sql in schema
        if kind == "table" and is_external_fts5(sql)
    ]
    fts5_shadows = fts5_shadow_tables(schema)
    vector_shadows, vector_metadata = vector_index_shadow_tables(schema)
    out.write("PRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;\n")
    has_sequence = False
    for kind, name, _tbl, _sql in schema:
        if kind != "table":
            continue
        if (
            name in fts5_shadows
            or any(name == fts_name for fts_name, _sql in fts5_tables)
            or name in vector_shadows
            or name in vector_metadata
        ):
            # FTS5 creates its shadow tables from the virtual-table DDL.
            # External-content indexes are rebuilt from their content table
            # after all ordinary table rows have been restored. Vector index
            # shadows are derived data; the later filter records index SQL.
            continue
        if name.lower() == "sqlite_sequence":
            has_sequence = True
            continue
        if is_internal(name):
            # sqlite_stat* and the like: statistics, rebuilt by ANALYZE.
            continue
        out.write(table_sql(client, name).rstrip().rstrip(";") + ";\n")
        counts[name] = 0
        for row in table_rows(client, name):
            if any(cell is None for cell in row):
                raise ExportError(f"table {name!r}: quote() returned no literal")
            out.write(
                f"INSERT INTO {quote_ident(name)} VALUES(" + ",".join(row) + ");\n"
            )
            counts[name] += 1
    if has_sequence:
        _c, rows = client.execute("SELECT quote(name), quote(seq) FROM sqlite_sequence")
        out.write("DELETE FROM sqlite_sequence;\n")
        for seq_name, seq in rows:
            out.write(f"INSERT INTO sqlite_sequence VALUES({seq_name},{seq});\n")
    for name, sql in fts5_tables:
        out.write(sql.rstrip().rstrip(";") + ";\n")
        quoted = quote_ident(name)
        out.write(f"INSERT INTO {quoted}({quoted}) VALUES('rebuild');\n")
    for kind, name, _tbl, sql in schema:
        if kind in ("index", "view", "trigger") and not is_internal(name):
            if _tbl in vector_shadows:
                continue
            out.write(sql.rstrip().rstrip(";") + ";\n")
    out.write("COMMIT;\n")
    return counts


def main(argv=None, stdin=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--base", required=True, help="the database's libsql base URL")
    parser.add_argument("--out", required=True, help="where to write the dump")
    parser.add_argument("--deadline-seconds", type=int, default=3600)
    args = parser.parse_args(argv)
    configured_page_rows = os.environ.get("TURSO_PAGED_PAGE_ROWS")
    if configured_page_rows is not None:
        if not configured_page_rows or any(
            char < "0" or char > "9" for char in configured_page_rows
        ):
            print(
                "paged_dump: TURSO_PAGED_PAGE_ROWS must be a positive integer",
                file=sys.stderr,
            )
            return 2
        page_rows = int(configured_page_rows)
        if page_rows < 1:
            print(
                "paged_dump: TURSO_PAGED_PAGE_ROWS must be a positive integer",
                file=sys.stderr,
            )
            return 2
        global PAGE_ROWS
        PAGE_ROWS = page_rows
    token = (stdin or sys.stdin).readline().strip()
    if not token:
        print("paged_dump: no database token on stdin", file=sys.stderr)
        return 2
    if os.path.lexists(args.out):
        print(
            "paged_dump: refusing to overwrite an existing output path", file=sys.stderr
        )
        return 2
    client = LibsqlHttp(
        args.base, token, time.monotonic() + max(1, args.deadline_seconds)
    )
    try:
        with open(args.out, "x", encoding="utf-8") as out:
            counts = write_dump(client, out)
    except Unsupported as exc:
        _remove(args.out)
        print(f"paged_dump: needs the /dump path: {exc}", file=sys.stderr)
        return 3
    except (ExportError, OSError) as exc:
        _remove(args.out)
        print(f"paged_dump: export failed: {exc}", file=sys.stderr)
        return 1
    total = sum(counts.values())
    print(f"paged_dump: wrote {len(counts)} table(s), {total} row(s)")
    return 0


def _remove(path):
    try:
        os.unlink(path)
    except FileNotFoundError:
        pass


if __name__ == "__main__":
    sys.exit(main())
