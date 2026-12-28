#!/usr/bin/env python3
"""fq_common.py — shared helpers for the fleet-queue backup system.

Canonical home: developing-today/code, infra/fleet-queue-backup/.
Implements slice 6 of the fleet unification design (#8575) for the
queue store: a scheduled Turso -> D1 export of the fleet-queue
database (#8584), plus the restore drill that proves the D1 copy can
be brought back into a live Turso store.

Credential contract: this module never reads credential files and
never prints a credential. Callers pass tokens in memory (the systemd
wrapper fetches them from the vault by name at runtime and exports
them only to its own process tree; see systemd/run-export.sh).

Transport contracts:
- The Turso/libsql side speaks the libsql HTTP pipeline protocol
  (POST {url}/v2/pipeline) with typed statement arguments, so row
  values never pass through SQL text on the restore path.
- The export path generates SQL text for the D1 import API. Every
  literal in that text is produced by SQLite itself (SELECT quote(...)),
  never by Python string formatting, so escaping is the database's own.
- Paged reads follow the repo pagination contract (#6622): a paged
  read is complete, bounded, or says so. Every page loop carries a
  bound whose breach is an error naming the listing.
"""

import base64
import concurrent.futures
import hashlib
import http.client
import json
import os
import re
import threading
import time
import urllib.parse
import urllib.request

_DEFAULT_URLOPEN = urllib.request.urlopen
_THREAD_CONNS = threading.local()

HERE = os.path.dirname(os.path.abspath(__file__))
FQ_DIR = os.path.dirname(HERE)

# The fleet-queue store (pkgs/fleet turso_queue::DEFAULT_TURSO_URL and
# TURSO_TOKEN_SECRET_NAME name the same pair for the broker).
DEFAULT_TURSO_URL = "https://fleet-queue-dezren39.aws-us-east-1.turso.io"
TURSO_TOKEN_SECRET_NAME = "turso.fleet-queue-rw-token"
CLOUDFLARE_TOKEN_SECRET_NAME = "cloudflare.api-token-account-wide"
DEFAULT_D1_NAME = "fleet-queue-backup"
# CF-3 (#14943): after CF-2's cutover the live queue plane is itself
# a D1 database named `fleet-queue`; the backup copy stays the
# separate D1 database `fleet-queue-backup`. The two names must never
# be conflated (see tests/test_database_name_contract.py).
LIVE_D1_NAME = "fleet-queue"
META_TABLE = "_fleet_queue_backup_meta"
RETIRED_ARCHIVE_META_TABLE = "_fleet_queue_retired_archive_meta"

# Page size / bound for row reads (#6622): at 500 rows per page and a
# 200,000-page bound this admits 100M rows per table — far above the
# queue store's real size — while guaranteeing every loop terminates.
PAGE_ROWS = 500
MAX_PAGES = 200_000

HTTP_TIMEOUT_SECONDS = 120

# The D1 import upload PUTs the whole dump in one request (~1 GB for
# the live queue store); it gets a far longer socket timeout than the
# JSON API calls above it.
UPLOAD_TIMEOUT_SECONDS = 3600

# D1 caps one SQL statement at 100,000 bytes, and the import API
# enforces it: a larger statement fails the whole import with
# SQLITE_TOOBIG (seen live on the first #8584 export; the D1 import
# docs' "Statement too long" section names the same limit). A row
# whose quote()-rendered INSERT exceeds the cap is split instead:
# its largest TEXT/BLOB cells are chunked, chunk 1 riding the INSERT
# and the rest appended by UPDATE ... SET col = col || '<chunk>'
# statements keyed on the table's primary key, each statement under
# the cap. build_dump records every split so the exporter can verify
# the reassembled lengths in D1 after the import.
MAX_IMPORT_STATEMENT_BYTES = 90_000
SPLIT_CHUNK_BYTES = 40_000


def _shape(value):
    return type(value).__name__


# ------------------------------------------------------------ HTTP core
TRANSPORT_ATTEMPTS = 5
HTTP_429_ATTEMPTS = 5


def http_json(method, url, token, payload=None, timeout=HTTP_TIMEOUT_SECONDS):
    """One JSON HTTP call; returns the parsed body.

    HTTP failures raise RuntimeError (see _http_json_once), except
    HTTP 429 responses which use a bounded exponential retry. Transport
    failures (connection reset, timeout, DNS) are retried with
    backoff first: over the fleet's paths a single reset hours into
    a restore must not be fatal (live drill run, #8584). Retrying a
    write whose first attempt may have landed is safe here -- primary
    keys reject duplicates loudly, and both the export and the drill
    verify final counts and fail loudly rather than pass a wrong
    copy.
    """
    last_exc = None
    rate_limit_exc = None
    for attempt in range(TRANSPORT_ATTEMPTS):
        try:
            return _http_json_once(method, url, token, payload, timeout)
        except urllib.error.HTTPError as exc:
            if exc.code != 429:
                detail = exc.read().decode(errors="replace")[:300]
                raise RuntimeError(
                    f"{method} {url} -> HTTP {exc.code}: {detail}"
                ) from exc
            rate_limit_exc = exc
            if attempt + 1 < HTTP_429_ATTEMPTS:
                # D1 reports transient overload as HTTP 429 / code 7429.
                time.sleep(min(30, 2 ** (attempt + 1)))
        except (
            urllib.error.URLError,
            TimeoutError,
            OSError,
            # A response truncated mid-body (IncompleteRead) is a
            # transport failure, not an API answer: seen live on the
            # CF-3 D1 export's paged reads through the egress proxy
            # (2026-11-26, #14943) after ~30 minutes of clean pages.
            http.client.HTTPException,
        ) as exc:
            last_exc = exc
            if attempt + 1 < TRANSPORT_ATTEMPTS:
                time.sleep(min(30, 2 ** (attempt + 1)))
    if rate_limit_exc is not None:
        detail = rate_limit_exc.read().decode(errors="replace")[:300]
        raise RuntimeError(
            f"{method} {url} -> HTTP 429 after {HTTP_429_ATTEMPTS} attempts: {detail}"
        ) from rate_limit_exc
    raise RuntimeError(f"{method} {url} failed: {last_exc}") from last_exc


def _evict_pooled_conn(key):
    pool = getattr(_THREAD_CONNS, "pool", None)
    if pool is None:
        return
    entry = pool.pop(key, None)
    if entry is not None:
        conn, _prev_timeout = entry
        try:
            conn.close()
        except Exception:  # noqa: BLE001 - best-effort socket close
            pass


def _get_pooled_conn(scheme, host, port, timeout):
    pool = getattr(_THREAD_CONNS, "pool", None)
    if pool is None:
        pool = {}
        _THREAD_CONNS.pool = pool
    key = (scheme, host, port)
    entry = pool.get(key)
    if entry is not None:
        conn, prev_timeout = entry
        if prev_timeout == timeout:
            return key, conn, True
        _evict_pooled_conn(key)
    cls = (
        http.client.HTTPSConnection if scheme == "https" else http.client.HTTPConnection
    )
    conn = cls(host, port, timeout=timeout)
    pool[key] = (conn, timeout)
    return key, conn, False


def _http_json_once(method, url, token, payload=None, timeout=HTTP_TIMEOUT_SECONDS):
    """One JSON HTTP call with a bearer token; returns the parsed body.

    One attempt. HTTP failures raise RuntimeError naming the
    endpoint (never the token); transport failures propagate raw so
    http_json can retry them. When urllib.request.urlopen has not been
    monkeypatched (normal runtime), reuses per-thread keep-alive
    connections so paged D1 reads avoid a fresh TLS handshake per page.
    """
    data = None if payload is None else json.dumps(payload).encode()
    parsed = urllib.parse.urlsplit(url)
    if urllib.request.urlopen is _DEFAULT_URLOPEN and parsed.scheme in (
        "http",
        "https",
    ):
        target = parsed.path or "/"
        if parsed.query:
            target += "?" + parsed.query
        headers = {
            "User-Agent": "fleet-d1-client/1",
            "Authorization": f"Bearer {token}",
            "Connection": "keep-alive",
        }
        if data is not None:
            headers["Content-Type"] = "application/json"
        for _keepalive_try in range(2):
            key, conn, reused = _get_pooled_conn(
                parsed.scheme, parsed.hostname, parsed.port, timeout
            )
            try:
                conn.request(method, target, body=data, headers=headers)
                resp = conn.getresponse()
                body = resp.read()
                conn_hdr = (resp.getheader("Connection") or "").lower()
                if "close" in conn_hdr:
                    _evict_pooled_conn(key)
            except (
                http.client.RemoteDisconnected,
                http.client.BadStatusLine,
                BrokenPipeError,
                ConnectionResetError,
            ):
                _evict_pooled_conn(key)
                if reused and _keepalive_try == 0:
                    continue
                raise
            except Exception:
                _evict_pooled_conn(key)
                raise
            if resp.status in (301, 302, 303, 307, 308):
                break
            if resp.status >= 400:
                detail = body.decode(errors="replace")[:300]
                raise RuntimeError(f"{method} {url} -> HTTP {resp.status}: {detail}")
            return json.loads(body.decode())
    req = urllib.request.Request(url, data=data, method=method)
    # Cloudflare (d1-gateway) refuses the default Python-urllib agent.
    req.add_header("User-Agent", "fleet-d1-client/1")
    req.add_header("Authorization", f"Bearer {token}")
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return json.loads(resp.read().decode())
    except urllib.error.HTTPError:
        raise


# ------------------------------------------------------- libsql (Turso)
def hrana_value(value):
    """Encode one Python value as a libsql/Hrana JSON value."""
    if value is None:
        return {"type": "null"}
    if isinstance(value, bool):
        return {"type": "integer", "value": str(1 if value else 0)}
    if isinstance(value, int):
        return {"type": "integer", "value": str(value)}
    if isinstance(value, float):
        return {"type": "float", "value": value}
    if isinstance(value, (bytes, bytearray)):
        return {"type": "blob", "value": base64.b64encode(bytes(value)).decode()}
    if isinstance(value, str):
        return {"type": "text", "value": value}
    raise ValueError(f"cannot encode {_shape(value)} as a libsql value")


def python_value(cell):
    """Decode one libsql/Hrana JSON value cell to a Python value."""
    kind = cell.get("type")
    if kind == "null":
        return None
    if kind == "integer":
        return int(cell["value"])
    if kind == "float":
        return float(cell["value"])
    if kind == "text":
        return cell["value"]
    if kind == "blob":
        return base64.b64decode(cell["value"])
    raise ValueError(f"unknown libsql value type {kind!r}")


class LibsqlClient:
    """Minimal libsql HTTP pipeline client (one statement per request)."""

    def __init__(self, url, token):
        self.base = url.rstrip("/")
        self.token = token

    def execute(self, sql, args=()):
        stmt = {"sql": sql}
        if args:
            stmt["args"] = [hrana_value(a) for a in args]
        body = {"requests": [{"type": "execute", "stmt": stmt}, {"type": "close"}]}
        data = http_json("POST", f"{self.base}/v2/pipeline", self.token, body)
        results = data.get("results") or []
        if not results or results[0].get("type") != "ok":
            raise RuntimeError(
                f"libsql execute failed for {sql[:80]!r}: {str(data)[:300]}"
            )
        result = results[0]["response"]["result"]
        cols = [c["name"] for c in result.get("cols", [])]
        rows = [
            tuple(python_value(cell) for cell in row) for row in result.get("rows", [])
        ]
        return cols, rows

    def execute_many(self, statements):
        """Run (sql, args) pairs as one pipeline batch; raises on any error."""
        requests = [
            {"type": "execute", "stmt": _stmt(sql, args)} for sql, args in statements
        ]
        requests.append({"type": "close"})
        data = http_json(
            "POST", f"{self.base}/v2/pipeline", self.token, {"requests": requests}
        )
        for item in data.get("results") or []:
            if item.get("type") != "ok":
                raise RuntimeError(f"libsql batch failed: {str(item)[:300]}")


def _stmt(sql, args):
    stmt = {"sql": sql}
    if args:
        stmt["args"] = [hrana_value(a) for a in args]
    return stmt


# ------------------------------------------------------- schema reading
def read_schema(client, *, retired_archive=False):
    """All user schema objects as (type, name, tbl_name, sql), in
    creation order. Internal sqlite_% objects, Cloudflare-internal
    _cf_* objects, Turso-internal __turso_internal_* bookkeeping, and
    this system's own meta table are excluded: none of them is queue
    user data, and none is ever part of a backup copy. The meta table
    is written by the export, not copied from the source."""
    if retired_archive:
        _cols, rows = client.execute(
            "SELECT type, name, tbl_name, sql FROM sqlite_master "
            "WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' "
            "AND substr(name, 1, 4) <> '_cf_' ORDER BY rowid"
        )
        return rows
    _cols, rows = client.execute(
        "SELECT type, name, tbl_name, sql FROM sqlite_master "
        "WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' "
        # Cloudflare-internal objects (_cf_KV and friends) are managed
        # by the platform and the D1 query API refuses to read them
        # (SQLITE_AUTH, seen live on fleet-queue 2026-11-26, #14943);
        # they are not user data and never part of a backup copy.
        "AND substr(name, 1, 4) <> '_cf_' "
        # Turso/libSQL-internal bookkeeping rides along when the plane
        # is seeded from Turso, and the backup gains companion rows
        # after an import (two one-row __turso_internal_seq_* tables
        # observed on fleet-queue-backup 2026-11-27, #14943). Both the
        # export record and the drill re-read skip them, or every drill
        # refuses a faithful copy as smeared.
        "AND substr(name, 1, 17) <> '__turso_internal_' "
        "AND name <> ? ORDER BY rowid",
        (META_TABLE,),
    )
    return rows


def table_names(schema):
    return [name for kind, name, _tbl, _sql in schema if kind == "table"]


def count_rows(client, table):
    _cols, rows = client.execute(f'SELECT count(*) FROM "{table}"')
    return rows[0][0]


def table_counts(client, schema):
    return {name: count_rows(client, name) for name in table_names(schema)}


_HALVABLE_ERROR_MARKERS = (
    "incompleteread",
    "json",
    "expecting value",
    "unterminated",
    "too large",
    "response size",
    "truncated",
    "exceeded",
    "timeout",
    "timed out",
    "connection reset",
    "broken pipe",
    "remote end closed",
    "http 502",
    "http 503",
    "http 504",
)


def _is_halvable_page_error(exc):
    if isinstance(
        exc,
        (
            http.client.HTTPException,
            json.JSONDecodeError,
            urllib.error.URLError,
            TimeoutError,
            OSError,
        ),
    ):
        return True
    if isinstance(exc, RuntimeError):
        msg = str(exc).lower()
        return any(marker in msg for marker in _HALVABLE_ERROR_MARKERS)
    return False


def read_table_quoted(client, table, ncols):
    """Yield rows of `table` with every cell pre-rendered by SQLite's
    quote() as SQL literal text — the export's escaping oracle.

    Column names come from the schema itself, via a zero-row probe, so
    quote() wraps the real columns in order. Rowid tables are paged by
    rowid (WHERE rowid > last ORDER BY rowid), so each page reads only
    its own rows; paging by OFFSET re-read every earlier row on every
    page, which on a 400k-row Turso table cost hundreds of millions of
    row reads and most of an hour. A table without a rowid (WITHOUT
    ROWID) falls back to OFFSET. Both carry the #6622 bound: a table
    whose pages never shorten past the bound raises instead of looping
    forever. When a page read hits a transient truncation, JSON, or
    size error and `page_rows` exceeds the floor (100), it halves the
    page size and retries the same page so large tables stay fast
    without failing on oversized responses.
    """
    colnames, _probe = client.execute(f'SELECT * FROM "{table}" LIMIT 0')
    if len(colnames) != ncols:
        raise RuntimeError(f"{table}: expected {ncols} columns, found {len(colnames)}")
    quoted = ", ".join(f'quote("{c}")' for c in colnames)
    # A client may declare a custom page size (D1SourceClient does): the
    # bound is on pages either way, so the termination guarantee holds.
    page_rows = max(1, int(getattr(client, "page_rows", PAGE_ROWS)))
    min_page_rows = min(page_rows, int(getattr(client, "min_page_rows", 100)))

    def _fetch_page(sql_for_size, args=(), allow_no_rowid=False):
        nonlocal page_rows
        while True:
            requested = page_rows
            try:
                _cols, fetched = client.execute(sql_for_size(requested), args)
                return fetched, requested
            except Exception as exc:  # noqa: BLE001
                if _is_halvable_page_error(exc) and page_rows > min_page_rows:
                    page_rows = max(min_page_rows, page_rows // 2)
                    continue
                if allow_no_rowid:
                    return None, requested
                raise

    rows, fetched_size = _fetch_page(
        lambda n: f'SELECT _rowid_, {quoted} FROM "{table}" ORDER BY _rowid_ LIMIT {n}',
        allow_no_rowid=True,
    )
    if rows is not None:
        for _page in range(MAX_PAGES):
            for row in rows:
                yield tuple(row[1:])
            if len(rows) < fetched_size:
                return
            last_rowid = rows[-1][0]
            rows, fetched_size = _fetch_page(
                lambda n: (
                    f'SELECT _rowid_, {quoted} FROM "{table}" WHERE _rowid_ > ? '
                    f"ORDER BY _rowid_ LIMIT {n}"
                ),
                (last_rowid,),
            )
        raise RuntimeError(
            f"{table}: pagination exceeded {MAX_PAGES} pages of {page_rows}; "
            "refusing to page unboundedly"
        )
    offset = 0
    for _page in range(MAX_PAGES):
        rows, fetched_size = _fetch_page(
            lambda n: f'SELECT {quoted} FROM "{table}" LIMIT {n} OFFSET {offset}'
        )
        for row in rows:
            yield row
        if len(rows) < fetched_size:
            return
        offset += fetched_size
    raise RuntimeError(
        f"{table}: pagination exceeded {MAX_PAGES} pages of {page_rows}; "
        "refusing to page unboundedly"
    )


def _decode_literal(literal):
    """Inverse of SQLite quote() for TEXT and BLOB literals.

    Returns ("text", str) or ("blob", bytes); (None, None) for anything
    else (numbers, NULL) -- those are never split candidates.
    """
    if len(literal) >= 2 and literal.startswith("'") and literal.endswith("'"):
        return "text", literal[1:-1].replace("''", "'")
    if len(literal) >= 3 and literal.startswith("X'") and literal.endswith("'"):
        return "blob", bytes.fromhex(literal[2:-1])
    return None, None


def _render_literal(kind, value):
    if kind == "text":
        return "'" + value.replace("'", "''") + "'"
    return "X'" + value.hex().upper() + "'"


def _value_chunks(kind, value, first_budget=None):
    """Chunk a decoded TEXT/BLOB value: the first chunk is at most
    `first_budget` bytes (default SPLIT_CHUNK_BYTES), later chunks at
    most SPLIT_CHUNK_BYTES; sizes are UTF-8 bytes for text and a UTF-8
    sequence is never split."""
    limit = first_budget or SPLIT_CHUNK_BYTES
    if kind == "text":
        chunks, current, size = [], "", 0
        for ch in value:
            n = len(ch.encode("utf-8"))
            if current and size + n > limit:
                chunks.append(current)
                current, size = "", 0
                limit = SPLIT_CHUNK_BYTES
            current += ch
            size += n
        if current or not chunks:
            chunks.append(current)
        return chunks
    chunks = [value[:limit]]
    rest = value[limit:]
    chunks.extend(
        rest[i : i + SPLIT_CHUNK_BYTES] for i in range(0, len(rest), SPLIT_CHUNK_BYTES)
    )
    return [c for c in chunks if c] or [b""]


def _create_defs(create_sql):
    """The top-level definitions inside a CREATE TABLE's parentheses,
    split on top-level commas, or None if the parens do not parse."""
    start = create_sql.find("(")
    if start < 0:
        return None
    depth, end = 0, None
    for i in range(start, len(create_sql)):
        if create_sql[i] == "(":
            depth += 1
        elif create_sql[i] == ")":
            depth -= 1
            if depth == 0:
                end = i
                break
    if end is None:
        return None
    defs, depth, cur = [], 0, ""
    for ch in create_sql[start + 1 : end]:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == "," and depth == 0:
            defs.append(cur)
            cur = ""
        else:
            cur += ch
    if cur.strip():
        defs.append(cur)
    return defs


def _is_constraint_def(d):
    """True when a CREATE TABLE definition is a constraint clause
    rather than a column: its first token is exactly PRIMARY, FOREIGN,
    UNIQUE, CHECK or CONSTRAINT. A first-token test, not a prefix
    test -- the live tasks table has a column named check_outcome,
    which a prefix test on CHECK silently swallowed (#8584)."""
    parts = d.strip().split(None, 1)
    if not parts:
        return False
    token = parts[0].strip('"`[]').upper()
    return token in ("PRIMARY", "FOREIGN", "UNIQUE", "CHECK", "CONSTRAINT")


def table_columns(create_sql):
    """Column names of a CREATE TABLE, in definition order.

    Constraint definitions (PRIMARY KEY / FOREIGN KEY / UNIQUE /
    CHECK / CONSTRAINT) are not columns and are skipped. The D1 query
    API refuses PRAGMA statements (SQLITE_AUTH), so the restore drill
    gets column order from the CREATE text it already fetched rather
    than from PRAGMA table_info.
    """
    cols = []
    for d in _create_defs(create_sql) or []:
        d = d.strip()
        if _is_constraint_def(d):
            continue
        m = re.match(
            r'^(?:"([^"]+)"|`([^`]+)`|\[([^\]]+)\]|([A-Za-z_][A-Za-z0-9_]*))\s',
            d,
        )
        if m:
            cols.append(next(g for g in m.groups() if g is not None))
    return cols


def table_column_types(create_sql):
    """Column name -> declared type (uppercased) for a CREATE TABLE.

    The declared type is the text after the column name up to the
    first constraint keyword or '(' -- e.g. "INTEGER", "TEXT",
    "DOUBLE PRECISION", "UNSIGNED BIG INT", or "" for a typeless
    column.
    """
    types = {}
    for d in _create_defs(create_sql) or []:
        d = d.strip()
        if _is_constraint_def(d):
            continue
        m = re.match(
            r'^(?:"([^"]+)"|`([^`]+)`|\[([^\]]+)\]|([A-Za-z_][A-Za-z0-9_]*))\s+(.*)$',
            d,
            re.DOTALL,
        )
        if m:
            name = next(g for g in m.groups()[:4] if g is not None)
            raw = re.split(
                r"\(|\bPRIMARY\b|\bNOT\b|\bNULL\b|\bDEFAULT\b|\bCHECK\b"
                r"|\bREFERENCES\b|\bUNIQUE\b|\bCOLLATE\b|\bGENERATED\b",
                m.group(5),
                flags=re.IGNORECASE,
            )[0]
            types[name] = raw.strip().upper()
    return types


def _pk_columns(create_sql):
    """Primary-key column names from a CREATE TABLE statement, or None.

    Handles the two shapes the queue schema uses: a table-level
    PRIMARY KEY (a, b) definition and an inline column PRIMARY KEY.
    The parenthesised body is split into top-level definitions first,
    so a single-line CREATE cannot confuse the match.
    """
    defs = _create_defs(create_sql)
    if defs is None:
        return None
    for d in defs:
        m = re.match(r"\s*PRIMARY\s+KEY\s*\(([^)]*)\)", d, re.IGNORECASE)
        if m:
            return [c.strip().strip('"`[]') for c in m.group(1).split(",")]
    for d in defs:
        d = d.strip()
        if _is_constraint_def(d):
            continue
        m = re.match(r'"?([A-Za-z_][A-Za-z0-9_]*)"?\s+', d)
        if m and re.search(r"\bPRIMARY\s+KEY\b", d, re.IGNORECASE):
            return [m.group(1)]
    return None


def _split_row_insert(table, colnames, row, pk_cols, splits):
    """Render one oversized row as an INSERT plus UPDATE appends.

    The largest splittable (TEXT/BLOB) cells are chunked until the
    INSERT fits under MAX_IMPORT_STATEMENT_BYTES; the remaining chunks
    are appended by UPDATEs keyed on the primary key (or, when the
    table declares none, on every unsplit column) with a running-length
    guard, so a mis-keyed UPDATE matches nothing instead of corrupting
    a row. Every split is recorded in `splits` as (table, column,
    where_sql, expected_length) for post-import verification. A row
    that cannot be split safely raises: a loud failure beats a silently
    wrong backup copy.
    """
    cells = list(row)
    key_idx = [colnames.index(c) for c in pk_cols] if pk_cols else None
    split_cells = {}
    while True:
        stmt = f'INSERT INTO "{table}" VALUES (' + ", ".join(cells) + ");"
        if len(stmt.encode("utf-8")) <= MAX_IMPORT_STATEMENT_BYTES:
            break
        candidates = [
            i
            for i in range(len(cells))
            if i not in split_cells
            and i not in (key_idx or [])
            and _decode_literal(cells[i])[0] is not None
        ]
        if not candidates:
            raise RuntimeError(
                f"{table}: row exceeds the D1 statement limit and has no "
                "splittable cell left; refusing to emit it"
            )
        target = max(candidates, key=lambda i: len(cells[i].encode("utf-8")))
        kind, value = _decode_literal(cells[target])
        byte_len = len(value.encode("utf-8")) if kind == "text" else len(value)
        overflow = len(stmt.encode("utf-8")) - MAX_IMPORT_STATEMENT_BYTES
        first_budget = max(1024, byte_len - overflow)
        chunks = _value_chunks(kind, value, first_budget)
        if len(chunks) < 2:
            raise RuntimeError(f"{table}: oversized cell did not split into chunks")
        split_cells[target] = (kind, value, chunks)
        cells[target] = _render_literal(kind, chunks[0])
    if key_idx is None:
        key_idx = [i for i in range(len(cells)) if i not in split_cells]
        if not key_idx:
            raise RuntimeError(
                f"{table}: oversized row has no column left to key its "
                "UPDATE appends on; refusing to emit it"
            )
    where = " AND ".join(f'"{colnames[i]}" IS {row[i]}' for i in key_idx)
    out = [stmt]
    for target, (kind, value, chunks) in split_cells.items():
        col = colnames[target]
        done = len(chunks[0])
        for chunk in chunks[1:]:
            # SQLite's || always yields TEXT, so a BLOB cell's appends
            # CAST back to BLOB to keep the rebuilt value's storage
            # class (and bytes) identical to the source.
            expr = f'"{col}" || {_render_literal(kind, chunk)}'
            if kind == "blob":
                expr = f"CAST({expr} AS BLOB)"
            update = (
                f'UPDATE "{table}" SET "{col}" = {expr} '
                f'WHERE {where} AND length("{col}") = {done};'
            )
            if len(update.encode("utf-8")) > MAX_IMPORT_STATEMENT_BYTES:
                raise RuntimeError(
                    f"{table}: UPDATE append for column {col} exceeds the "
                    "D1 statement limit; refusing to emit it"
                )
            out.append(update)
            done += len(chunk)
        splits.append((table, col, where, len(value)))
    return out


def read_table_schema(client, table):
    """The table's current CREATE sql, read at the moment of use, or
    None if the table is gone."""
    _cols, rows = client.execute(
        "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?",
        (table,),
    )
    return rows[0][0] if rows else None


def _fresh_table_shape(client, name):
    """(create_sql, colnames) for `name`, captured at the same instant.

    The CREATE is re-read beside a zero-row probe and the pair is
    retried until they agree: a migration landing between the two
    reads retries, and one that never settles fails the export here,
    naming the drift, instead of emitting a dump whose CREATE and
    INSERTs disagree until import time (#15081). When the CREATE
    text does not parse into column names, the probe alone is the
    shape (the pre-#15081 behaviour for exotic CREATEs).
    """
    for _attempt in range(3):
        sql = read_table_schema(client, name)
        if sql is None:
            raise RuntimeError(f"{name}: table vanished during export")
        colnames, _probe = client.execute(f'SELECT * FROM "{name}" LIMIT 0')
        expected = table_columns(sql)
        if not expected or list(colnames) == expected:
            return sql, colnames
    raise RuntimeError(
        f"{name}: schema drifted during export: CREATE defines "
        f"{expected}, live table has {list(colnames)}"
    )


def _is_unique_index(sql):
    return bool(re.match(r"\s*CREATE\s+UNIQUE\s+INDEX\b", sql or "", re.IGNORECASE))


def build_dump(client, exported_at, *, retired_archive=False):
    """A complete, re-importable SQL dump of the store as D1-safe text.

    Layout: DROP + CREATE for every table, then INSERTs (literals by
    quote()), then indexes/views/triggers, then the meta table holding
    the export timestamp and the per-table row counts the restore
    drill and the freshness readout verify against. Returns
    (dump_text, counts, splits), where splits records each row that
    had to be chunked for the D1 statement limit (see
    _split_row_insert), for post-import verification.

    The opening schema read fixes only the table set and the DROP
    order. Each table's CREATE is captured at the moment that table
    is read (_fresh_table_shape): the source is live and migrates
    under the export, and pairing an opening-capture CREATE with
    rows read minutes later corrupts the dump when a column lands
    in between (#15081).
    """
    schema = (
        read_schema(client, retired_archive=True)
        if retired_archive
        else read_schema(client)
    )
    meta_table = RETIRED_ARCHIVE_META_TABLE if retired_archive else META_TABLE
    if retired_archive and any(name == meta_table for _, name, _, _ in schema):
        raise RuntimeError("retired source collides with the archive metadata name")
    tables = [name for kind, name, _t, _sql in schema if kind == "table"]
    # Counts are taken from the rows actually emitted below, never from
    # a separate COUNT(*) pass: on the live store the two reads smear
    # (rows land between them), which made the exporter's read-back
    # check fail on a faithful copy and left the meta describing no
    # copy that ever existed (live run 4, #8584). Emitted counts make
    # the meta, the read-back check and the restore drill all describe
    # the same artifact.
    counts = {name: 0 for name in tables}
    lines = [
        "-- fleet-queue-backup export (#8584)",
        f"-- exported_at: {exported_at}",
        f"-- source tables: {len(tables)}",
        "PRAGMA defer_foreign_keys = true;",
    ]
    # Drop every object the dump recreates, dependents first, so the
    # dump is idempotent against a target already holding a copy
    # (re-import is the scheduled refresh path, not an error).
    for kind, name, _t, _sql in schema:
        if kind in ("trigger", "view", "index"):
            lines.append(f'DROP {kind.upper()} IF EXISTS "{name}";')
    for name in tables:
        lines.append(f'DROP TABLE IF EXISTS "{name}";')
    create_lines = []
    body = []
    splits = []

    def _dump_table(name):
        sql, colnames = _fresh_table_shape(client, name)
        pk_cols = _pk_columns(sql)
        t_body = []
        t_splits = []
        t_count = 0
        for row in read_table_quoted(client, name, len(colnames)):
            t_count += 1
            stmt = f'INSERT INTO "{name}" VALUES (' + ", ".join(row) + ");"
            if len(stmt.encode("utf-8")) <= MAX_IMPORT_STATEMENT_BYTES:
                t_body.append(stmt)
            else:
                t_body.extend(_split_row_insert(name, colnames, row, pk_cols, t_splits))
        return sql.rstrip().rstrip(";") + ";", t_body, t_count, t_splits

    workers = max(1, int(getattr(client, "parallel_workers", 1)))
    if workers > 1 and len(tables) > 1:
        with concurrent.futures.ThreadPoolExecutor(
            max_workers=min(workers, len(tables))
        ) as executor:
            results = list(executor.map(_dump_table, tables))
    else:
        results = [_dump_table(name) for name in tables]
    for name, (create_sql, t_body, t_count, t_splits) in zip(tables, results):
        create_lines.append(create_sql)
        body.extend(t_body)
        counts[name] = t_count
        splits.extend(t_splits)
    lines.extend(create_lines)
    # D1 always enforces foreign keys. A key a child row points at must
    # be unique when the row lands, so UNIQUE indexes go in before the
    # rows (a parent whose id is unique only by index otherwise fails
    # with "foreign key mismatch"), and the checks wait for the end of
    # the import, since tables are not loaded parents first.
    unique_indexes = [
        sql
        for kind, _name, _t, sql in schema
        if kind == "index" and _is_unique_index(sql)
    ]
    for sql in unique_indexes:
        lines.append(sql.rstrip().rstrip(";") + ";")
    lines.extend(body)
    for kind, _name, _t, sql in schema:
        if kind in ("index", "view", "trigger") and sql not in unique_indexes:
            lines.append(sql.rstrip().rstrip(";") + ";")
    lines.append(f'DROP TABLE IF EXISTS "{meta_table}";')
    lines.append(
        f'CREATE TABLE "{meta_table}" (key TEXT PRIMARY KEY, value TEXT NOT NULL);'
    )
    meta = {"exported_at": exported_at, "counts": counts}
    lines.append(
        f'INSERT INTO "{meta_table}" VALUES ('
        + ", ".join(
            "'" + s.replace("'", "''") + "'"
            for s in ("export", json.dumps(meta, sort_keys=True))
        )
        + ");"
    )
    return "\n".join(lines) + "\n", counts, splits


# ------------------------------------------------------------- Cloudflare
class D1Client:
    """The slice of the Cloudflare D1 API this system uses."""

    API = "https://api.cloudflare.com/client/v4"
    OVERLOAD_ATTEMPTS = 8

    def __init__(self, token, account_id):
        self.token = token
        self.account = account_id

    @staticmethod
    def _is_overload_error(exc_or_data):
        if isinstance(exc_or_data, dict):
            errors = exc_or_data.get("errors") or []
            if any(
                isinstance(err, dict)
                and (
                    err.get("code") == 7429
                    or "overloaded" in str(err.get("message", "")).lower()
                )
                for err in errors
            ):
                return True
            msg = str(exc_or_data).lower()
            return "7429" in msg or "overloaded" in msg
        msg = str(exc_or_data)
        lower = msg.lower()
        return (
            "-> HTTP 429:" in msg
            or "-> HTTP 503:" in msg
            or "-> HTTP 504:" in msg
            or "7429" in lower
            or "overloaded" in lower
        )

    def _call(self, method, path, payload=None):
        for attempt in range(self.OVERLOAD_ATTEMPTS):
            try:
                data = http_json(method, f"{self.API}{path}", self.token, payload)
            except RuntimeError as exc:
                if (
                    self._is_overload_error(exc)
                    and attempt + 1 < self.OVERLOAD_ATTEMPTS
                ):
                    time.sleep(min(15, 2**attempt))
                    continue
                raise
            if not data.get("success"):
                if (
                    self._is_overload_error(data)
                    and attempt + 1 < self.OVERLOAD_ATTEMPTS
                ):
                    time.sleep(min(15, 2**attempt))
                    continue
                raise RuntimeError(f"D1 API {method} {path} failed: {str(data)[:300]}")
            return data.get("result")
        raise RuntimeError(f"D1 API {method} {path} exhausted overload retries")

    def find_database(self, name):
        result = self._call("GET", f"/accounts/{self.account}/d1/database?name={name}")
        for db in result or []:
            if db.get("name") == name:
                return db
        return None

    def create_database(self, name):
        return self._call(
            "POST", f"/accounts/{self.account}/d1/database", {"name": name}
        )

    def query(self, db_id, sql, params=()):
        result = self._call(
            "POST",
            f"/accounts/{self.account}/d1/database/{db_id}/query",
            {"sql": sql, "params": list(params)},
        )
        if not result:
            return []
        return result[0].get("results") or []

    def import_sql(self, db_id, sql_text):
        """Import SQL text via the D1 import API (init -> upload -> ingest -> poll).

        The poll step identifies the import by the current_bookmark
        the ingest step returns (its at_bookmark); polling with the
        filename instead is rejected by the live API with
        "current_bookmark => Required" (seen on the first live run,
        2026-11-22, #8584). Completion is the result status reaching
        "complete"; a result error aborts.

        The upload is a single PUT of the whole dump (~1 GB for the
        live queue store), so it gets its own long timeout, and a
        transport failure re-runs init + upload (the dump is already
        built; an upload retry never re-reads the source). API-level
        errors are not retried: they do not heal.

        Idempotent recovery (#16070) follows Wrangler's d1/execute.ts:
        init without upload_url means the server validated the stored
        file using our MD5 etag and already started ingestion. Treat it
        as the first import response, not a request to ingest again.
        D1 does not return object length/hash metadata for this path;
        validation belongs to the server, not a client HEAD request.
        """
        digest = hashlib.md5(sql_text.encode()).hexdigest()
        data = sql_text.encode()
        filename = None
        first_response = None
        for attempt in range(3):
            init = self._call(
                "POST",
                f"/accounts/{self.account}/d1/database/{db_id}/import",
                {"action": "init", "etag": digest},
            )
            if not isinstance(init, dict):
                raise RuntimeError(
                    f"D1 import init returned an invalid response: {init!r}; "
                    "retryable: re-run the import"
                )
            if "upload_url" not in init:
                first_response = init
                break
            upload_url = init["upload_url"]
            filename = init.get("filename")
            if not isinstance(upload_url, str) or not upload_url or not filename:
                raise RuntimeError(
                    "D1 import init returned an invalid upload_url or missing "
                    f"filename (init result: {str(init)[:300]}); "
                    "retryable: re-run the import"
                )
            req = urllib.request.Request(upload_url, data=data, method="PUT")
            try:
                with urllib.request.urlopen(
                    req, timeout=UPLOAD_TIMEOUT_SECONDS
                ) as resp:
                    etag = resp.headers.get("etag", "").strip('"')
            except (urllib.error.URLError, TimeoutError, OSError) as exc:
                if attempt == 2:
                    raise RuntimeError(
                        f"D1 import upload failed after 3 attempts: {exc}"
                    ) from exc
                time.sleep(5)
                continue
            if etag == digest:
                break
            if attempt == 2:
                raise RuntimeError(
                    f"D1 import upload etag mismatch: sent {digest}, got {etag}"
                )
            time.sleep(5)
        resumed = first_response is not None
        if not resumed:
            first_response = self._call(
                "POST",
                f"/accounts/{self.account}/d1/database/{db_id}/import",
                {"action": "ingest", "etag": digest, "filename": filename},
            )
        if not isinstance(first_response, dict):
            raise RuntimeError(
                f"D1 import returned an invalid response: {first_response!r}; "
                "retryable: re-run the import"
            )
        if (
            first_response.get("error")
            or first_response.get("errors")
            or first_response.get("success") is False
            or first_response.get("status") == "error"
        ):
            raise RuntimeError(
                f"D1 import failed: {first_response}; retryable: re-run the import"
            )
        if first_response.get("status") == "complete":
            return first_response
        bookmark = first_response.get("at_bookmark")
        if not bookmark or (resumed and first_response.get("status") != "active"):
            raise RuntimeError(
                "D1 import returned an unrecognized response or no at_bookmark: "
                f"{first_response}; retryable: re-run the import"
            )
        # A full-store import executes ~600k statements server-side;
        # the poll bound (360 x 5s = 30 min) is sized to that, not to
        # the hermetic fixtures.
        for _attempt in range(360):
            poll = self._call(
                "POST",
                f"/accounts/{self.account}/d1/database/{db_id}/import",
                {"action": "poll", "current_bookmark": bookmark},
            )
            if not isinstance(poll, dict):
                raise RuntimeError(
                    f"D1 import poll returned an invalid response: {poll!r}; "
                    "retryable: re-run the import"
                )
            if (
                poll.get("error")
                or poll.get("errors")
                or poll.get("success") is False
                or poll.get("status") == "error"
            ):
                raise RuntimeError(
                    f"D1 import failed: {poll}; retryable: re-run the import"
                )
            if poll.get("status") == "complete":
                return poll
            if poll.get("status") not in ("active", "running"):
                raise RuntimeError(
                    f"D1 import poll returned an unrecognized response: {poll}; "
                    "retryable: re-run the import"
                )
            time.sleep(5)
        raise RuntimeError("D1 import did not complete within the poll bound")

    def delete_database(self, db_id):
        return self._call("DELETE", f"/accounts/{self.account}/d1/database/{db_id}")

    def read_meta(self, db_id):
        rows = self.query(
            db_id, f'SELECT value FROM "{META_TABLE}" WHERE key = ?', ("export",)
        )
        if not rows:
            return None
        return json.loads(rows[0]["value"])

    def counts(self, db_id, names):
        out = {}
        for name in names:
            rows = self.query(db_id, f'SELECT count(*) AS n FROM "{name}"')
            out[name] = rows[0]["n"]
        return out


class D1SourceClient:
    """A D1 database presented through the execute() shape build_dump
    consumes (the LibsqlClient interface), so the same dump builder
    exports a D1 source (CF-3, #14943) exactly as it exports the Turso
    source: schema from sqlite_master, rows rendered by SQLite's own
    quote() at the source — here the source is D1's query API, whose
    SQL engine is SQLite, so quote() keeps its escaping-oracle role.

    D1's query API returns rows as objects; execute() converts them
    to (cols, tuple-rows) in the response's column order. A zero-row
    result carries no column names in the response, so the one
    zero-row probe build_dump makes (SELECT * ... LIMIT 0) takes its
    columns from the table's CREATE text instead (table_columns —
    the same fallback the restore drill uses because D1 refuses
    PRAGMA). Cell values come back as JSON values (null / number /
    string); the queue schema's cells are TEXT/INTEGER, and quote()
    renders the literal text server-side, so no binary cell ever
    crosses this adapter on the export path.
    """

    # Larger pages paired with automatic halving down to min_page_rows
    # (100) in read_table_quoted: direct/keep-alive paths handle 1,000
    # rows cleanly (~10x fewer HTTP round-trips than 100-row pages),
    # while proxy-truncated paths fall back automatically without
    # failing the export (#14943).
    page_rows = 1000
    min_page_rows = 100
    # Default to 1 worker against a single D1 database: D1 runs on
    # single-threaded SQLite and enforces a 10-second resource window
    # (HTTP 429 code 7429); 6 concurrent workers hit 7429 in ~45s in
    # run 50983454642. Still tunable via FQ_D1_PARALLEL_WORKERS.
    parallel_workers = 1

    def __init__(self, d1, db_id):
        self.d1 = d1
        self.db_id = db_id
        self.page_rows = max(
            1, int(os.environ.get("FQ_D1_PAGE_ROWS", str(self.page_rows)))
        )
        self.parallel_workers = max(
            1, int(os.environ.get("FQ_D1_PARALLEL_WORKERS", str(self.parallel_workers)))
        )

    def execute(self, sql, args=()):
        rows = self.d1.query(self.db_id, sql, list(args))
        if rows:
            cols = list(rows[0].keys())
            return cols, [tuple(row.get(c) for c in cols) for row in rows]
        probe = re.match(r'SELECT \* FROM "([^"]+)" LIMIT 0\s*$', sql)
        if probe:
            create_sql = read_table_schema(self, probe.group(1))
            return (table_columns(create_sql) if create_sql else []), []
        return [], []
