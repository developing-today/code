#!/usr/bin/env python3
"""Atlas hosted shard-landing writer + GitHub estate leg (#35226, #37138).

This is the publish critical path that replaces the monolith-ledger
cycle: a hosted, bounded, idempotent writer that lands a real delta
into the shards-native serving set, with no laptop in the loop.

One landed chunk is written, under one globally allocated chunk id,
to all three stores the fan-out serves from:

* the scan shard (`atlas-core-internal-fleet-repos-03` by default):
  `chunks` + `chunk_occurrences` + `atlas_manifest.expected_chunks`
  refreshed from the live count, plus the publish ledger;
* the tier content store (`atlas-core-internal-content`):
  `sessions` + `messages` + `chunks` (+ `session_labels` when the
  store carries it) so shard hits hydrate;
* the tier keyword store (`atlas-core-internal-keyword`): the same
  rows plus `chunks_fts`, so the delta is keyword-searchable through
  the fan-out immediately.

Vectors: the mandated embedding space is Snowflake
`snowflake-arctic-embed-m-v2.0` (768-d); no free hosted route serves
that exact model (Workers AI does not carry it), and a foreign-model
vector must never be mixed into the shard. Chunks therefore land
keyword-searchable with a `vec_pending` row in `ingest_ledger`; the
embed lane backfills `vec_snowflake_m_v2_768_f32` from that ledger
(the writer already accepts a per-chunk vector when one is supplied,
and then records `vec_done`). Nothing here spends money: GitHub REST
with the Actions token, Turso writes with the per-run OIDC-fetched
token (name: turso.platform-api-token-atlas-search; per-store
vaulted tokens are read-only, so short-lived full-access tokens
are minted per store at runtime), counts-only output.

Idempotence is by `content_hash` anti-join against the scan shard
(the ledger of what is published lives in the shards, per #35226):
re-running the same delta lands zero new chunks. The per-source
watermark lives in the shard (`ingest_watermarks`) and advances only
after a successful land, so a died-mid-cycle run replays safely.

Sensitivity: the GitHub estate leg reads a private repo, so chunks
land as `personal` (internal tier). A record matching a secret-like
pattern is skipped whole and counted, never landed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sqlite3
import sys
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from datetime import datetime, timezone

SENSITIVITY = "personal"
DEFAULT_SHARD = "atlas-core-internal-fleet-repos-03"
DEFAULT_CONTENT = "atlas-core-internal-content"
DEFAULT_KEYWORD = "atlas-core-internal-keyword"
DEFAULT_REPO = "developing-today/code"
DEFAULT_SINCE = "2026-12-29T00:00:00Z"  # corpus freeze date (#35226)
MAX_CHUNK_CHARS = 6000
VEC_TABLE = "vec_snowflake_m_v2_768_f32"
EMBEDDING_MODEL_ID = "snowflake-arctic-embed-m-v2.0"

SECRET_LIKE = re.compile(
    r"(ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|"
    r"sk-[A-Za-z0-9]{20,}|AKIA[0-9A-Z]{16}|"
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----|xox[baprs]-[A-Za-z0-9-]{10,})"
)

LEDGER_DDL = [
    """CREATE TABLE IF NOT EXISTS ingest_ledger (
      content_hash TEXT PRIMARY KEY,
      chunk_id INTEGER NOT NULL,
      source TEXT NOT NULL,
      source_id TEXT NOT NULL,
      vec_state TEXT NOT NULL,
      landed_at TEXT NOT NULL)""",
    """CREATE TABLE IF NOT EXISTS ingest_watermarks (
      source TEXT PRIMARY KEY,
      watermark TEXT NOT NULL,
      updated_at TEXT NOT NULL)""",
    """CREATE TABLE IF NOT EXISTS ingest_id_allocator (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      next_id INTEGER NOT NULL)""",
]


def content_hash(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()


def chunk_text(text: str, max_chars: int = MAX_CHUNK_CHARS) -> list[str]:
    """Split at line boundaries; pieces partition the text exactly."""
    if len(text) <= max_chars:
        return [text] if text.strip() else []
    pieces, cur = [], ""
    for line in text.splitlines(keepends=True):
        while len(line) > max_chars:  # one overlong line: hard-split
            room = max_chars - len(cur)
            cur += line[:room]
            line = line[room:]
            pieces.append(cur)
            cur = ""
        if len(cur) + len(line) > max_chars:
            pieces.append(cur)
            cur = ""
        cur += line
    if cur.strip():
        pieces.append(cur)
    return [p for p in pieces if p.strip()]


@dataclass
class Record:
    source: str  # e.g. "github:developing-today/code"
    source_id: str  # message_id, globally unique
    session_id: str
    title: str
    role: str
    text: str
    created_at: str
    updated_at: str
    vecs: list[bytes] = field(default_factory=list)  # optional, per chunk


# ------------------------------------------------------------------ DBs


class Turso:
    """Minimal Hrana-over-HTTPS pipeline client for one shard DB."""

    def __init__(self, host: str, token: str):
        self.url = f"https://{host}/v2/pipeline"
        self.token = token

    def execute(self, sql: str, args: list | None = None) -> list[dict]:
        return self.execute_many([(sql, args)])[0]

    def execute_many(self, stmts: list) -> list[list[dict]]:
        """Many statements, one pipeline HTTP round-trip.

        Sequential per-statement execute() cost ~8 round-trips per
        landed chunk and dominated land time (200 records >10 min);
        the Hrana pipeline accepts a request list, so a whole batch
        of inserts rides one call. Raises on the first error result;
        statements before it in the batch may have applied — callers
        stay idempotent (content_hash anti-join + OR IGNORE).
        """
        requests = []
        for sql, args in stmts:
            stmt: dict = {"sql": sql}
            if args:
                stmt["args"] = [self._arg(a) for a in args]
            requests.append({"type": "execute", "stmt": stmt})
        requests.append({"type": "close"})
        body = json.dumps({"requests": requests}).encode()
        req = urllib.request.Request(
            self.url,
            data=body,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                payload = json.loads(resp.read())
        except urllib.error.HTTPError as exc:
            raise RuntimeError(f"turso HTTP {exc.code} for {self.url}") from exc
        out = []
        for result in payload["results"][: len(stmts)]:
            if result["type"] == "error":
                raise RuntimeError(f"turso error: {result['error'].get('message')}")
            res = result["response"]["result"]
            cols = [c["name"] for c in res["cols"]]
            out.append(
                [
                    {cols[i]: self._val(c) for i, c in enumerate(row)}
                    for row in res["rows"]
                ]
            )
        return out

    @staticmethod
    def _arg(value):
        if value is None:
            return {"type": "null"}
        if isinstance(value, bool):
            return {"type": "integer", "value": str(int(value))}
        if isinstance(value, int):
            return {"type": "integer", "value": str(value)}
        if isinstance(value, float):
            return {"type": "float", "value": value}
        if isinstance(value, bytes):
            import base64

            return {"type": "blob", "base64": base64.b64encode(value).decode()}
        return {"type": "text", "value": str(value)}

    @staticmethod
    def _val(cell):
        if cell["type"] == "null":
            return None
        if cell["type"] == "integer":
            return int(cell["value"])
        if cell["type"] == "float":
            return float(cell["value"])
        return cell.get("value")


class SqliteDB:
    """Same execute() surface over a local file (tests, local dry runs)."""

    def __init__(self, path: str = ":memory:"):
        self.conn = sqlite3.connect(path)
        self.conn.row_factory = sqlite3.Row

    def execute(self, sql: str, args: list | None = None) -> list[dict]:
        cur = self.conn.execute(sql, args or [])
        rows = [dict(r) for r in cur.fetchall()] if cur.description else []
        self.conn.commit()
        return rows

    def execute_many(self, stmts: list) -> list[list[dict]]:
        return [self.execute(sql, args) for sql, args in stmts]


def shard_host(name: str) -> str:
    return f"{name}-dezren39.aws-us-east-1.turso.io"


def mint_write_token(platform_token: str, db: str) -> str:
    """Short-lived full-access token for one store (1h).

    Per-store vaulted tokens are read-only (writes return BLOCKED,
    verified live 2027-01-02); the classify lane's mint route is
    the established write path.
    """
    req = urllib.request.Request(
        f"https://api.turso.tech/v1/organizations/dezren39/databases/{db}"
        "/auth/tokens?expiration=1h&authorization=full-access",
        data=b"",
        method="POST",
        headers={"Authorization": f"Bearer {platform_token}"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.load(resp)["jwt"]


_COLUMN_CACHE: dict = {}


def table_columns(db, table: str) -> list[str]:
    # Cached per store: introspection is one HTTP round-trip per
    # insert otherwise, which dominates land time (first live land
    # ran >10 min for 200 records).
    key = (id(db), table)
    if key not in _COLUMN_CACHE:
        _COLUMN_CACHE[key] = [
            r["name"] for r in db.execute(f"PRAGMA table_info({table})")
        ]
    return _COLUMN_CACHE[key]


def insert_known_stmt(
    db, table: str, values: dict, required: tuple = (), or_ignore: bool = False
):
    """(sql, args) inserting only columns the live table carries.

    The three stores were restored from the monolith and their exact
    column sets differ; introspection keeps the writer honest instead
    of assuming a schema. Returns None when the table is absent.
    """
    cols = table_columns(db, table)
    if not cols:
        if required:
            raise RuntimeError(f"required table {table} absent")
        return None
    missing = [c for c in required if c not in cols]
    if missing:
        raise RuntimeError(f"{table} missing required columns {missing}")
    use = [c for c in values if c in cols]
    verb = "INSERT OR IGNORE" if or_ignore else "INSERT"
    return (
        f"{verb} INTO {table} ({', '.join(use)}) VALUES ({', '.join('?' * len(use))})",
        [values[c] for c in use],
    )


def insert_known(
    db, table: str, values: dict, required: tuple = (), or_ignore: bool = False
) -> bool:
    stmt = insert_known_stmt(db, table, values, required, or_ignore)
    if stmt is None:
        return False
    db.execute(*stmt)
    return True


class StmtQueue:
    """Per-store statement queues flushed as pipeline batches.

    Order within a store is preserved (session before its messages
    before its chunks); cross-store atomicity never existed — a died
    run replays through the content_hash anti-join.
    """

    BATCH = 200

    def __init__(self):
        self.queues: dict = {}

    def add(self, db, stmt) -> None:
        if stmt is None:
            return
        q = self.queues.setdefault(id(db), (db, []))[1]
        q.append(stmt)
        if len(q) >= self.BATCH:
            self.flush(db)

    def flush(self, db=None) -> None:
        targets = (
            [(db, self.queues[id(db)][1])]
            if db is not None
            else list(self.queues.values())
        )
        for target, q in targets:
            if q:
                target.execute_many(q)
                q.clear()


# ------------------------------------------------------------- landing


def existing_hashes(db, hashes: list[str]) -> set[str]:
    found: set[str] = set()
    for i in range(0, len(hashes), 100):
        batch = hashes[i : i + 100]
        rows = db.execute(
            f"SELECT content_hash FROM chunks WHERE content_hash IN "
            f"({', '.join('?' * len(batch))})",
            batch,
        )
        found.update(r["content_hash"] for r in rows)
    return found


def allocate_ids(content_db, stores, n: int) -> int:
    """Reserve n globally-unique chunk ids; returns the first.

    Chunk ids are globally unique across tiers/stores (restored from
    one monolith), so allocation is a single atomic counter in the
    content store, seeded above every store's current MAX(id).
    """
    base = 0
    for db in stores:
        rows = db.execute("SELECT COALESCE(MAX(id), 0) AS m FROM chunks")
        base = max(base, int(rows[0]["m"]))
    for ddl in LEDGER_DDL[2:]:
        content_db.execute(ddl)
    content_db.execute(
        "INSERT OR IGNORE INTO ingest_id_allocator (id, next_id) VALUES (1, ?)",
        [base + 1],
    )
    rows = content_db.execute(
        "UPDATE ingest_id_allocator SET next_id = next_id + ? WHERE id = 1 "
        "RETURNING next_id",
        [n],
    )
    return int(rows[0]["next_id"]) - n


def land(records: list[Record], shard, content, keyword, dry_run: bool = False) -> dict:
    """Land records into shard+content+keyword. Idempotent by hash."""
    stats = {
        "records": len(records),
        "chunks_new": 0,
        "chunks_existing": 0,
        "skipped_secret_like": 0,
        "vec_pending": 0,
        "vec_done": 0,
    }
    planned = []  # (record, chunk_idx, text, hash, vec|None)
    for rec in records:
        if SECRET_LIKE.search(rec.text):
            stats["skipped_secret_like"] += 1
            continue
        for idx, piece in enumerate(chunk_text(rec.text)):
            vec = rec.vecs[idx] if idx < len(rec.vecs) else None
            planned.append((rec, idx, piece, content_hash(piece), vec))
    seen: set[str] = set()
    planned = [p for p in planned if not (p[3] in seen or seen.add(p[3]))]
    already = existing_hashes(shard, [p[3] for p in planned]) if planned else set()
    fresh = [p for p in planned if p[3] not in already]
    stats["chunks_existing"] = len(planned) - len(fresh)
    stats["chunks_new"] = len(fresh)
    if dry_run or not fresh:
        stats["vec_pending"] = sum(1 for p in fresh if p[4] is None)
        stats["vec_done"] = sum(1 for p in fresh if p[4] is not None)
        return stats

    for ddl in LEDGER_DDL[:2]:
        shard.execute(ddl)
    first_id = allocate_ids(content, [shard, content, keyword], len(fresh))
    now = datetime.now(timezone.utc).isoformat()
    fts_triggers = keyword.execute(
        "SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'chunks'"
    )
    sessions_done: set[str] = set()
    messages_done: set[str] = set()
    queue = StmtQueue()
    for offset, (rec, idx, piece, h, vec) in enumerate(fresh):
        cid = first_id + offset
        chunk_row = {
            "id": cid,
            "message_id": rec.source_id,
            "chunk_idx": idx,
            "text": piece,
            "content_hash": h,
            "sensitivity": SENSITIVITY,
        }
        if rec.session_id not in sessions_done:
            sessions_done.add(rec.session_id)
            for db in (content, keyword):
                queue.add(
                    db,
                    insert_known_stmt(
                        db,
                        "sessions",
                        {
                            "id": rec.session_id,
                            "title": rec.title,
                            "client": "github",
                            "created_at": rec.created_at,
                            "updated_at": rec.updated_at,
                        },
                        or_ignore=True,
                    ),
                )
                queue.add(
                    db,
                    insert_known_stmt(
                        db,
                        "session_labels",
                        {
                            "session_id": rec.session_id,
                            "kind": "github",
                            "topics": json.dumps(["fleet-repos"]),
                            "projects": json.dumps([]),
                            "sensitivity": SENSITIVITY,
                        },
                        or_ignore=True,
                    ),
                )
        for db in (content, keyword):
            if rec.source_id not in messages_done:
                queue.add(
                    db,
                    insert_known_stmt(
                        db,
                        "messages",
                        {
                            "id": rec.source_id,
                            "session_id": rec.session_id,
                            "role": rec.role,
                            "text": rec.text,
                            "created_at": rec.created_at,
                        },
                        or_ignore=True,
                    ),
                )
            queue.add(
                db,
                insert_known_stmt(
                    db,
                    "chunks",
                    chunk_row,
                    required=("id", "message_id", "text", "content_hash"),
                ),
            )
        messages_done.add(rec.source_id)
        queue.add(
            shard,
            insert_known_stmt(
                shard,
                "chunks",
                chunk_row,
                required=("id", "message_id", "text", "content_hash"),
            ),
        )
        if not fts_triggers:
            queue.add(
                keyword,
                ("INSERT INTO chunks_fts (rowid, text) VALUES (?, ?)", [cid, piece]),
            )
        queue.add(
            shard,
            insert_known_stmt(
                shard,
                "chunk_occurrences",
                {
                    "shard_chunk_id": cid,
                    "canonical_hash": h,
                    "source": rec.source_id,
                    "span_start": 0,
                    "span_end": len(piece),
                    "observed_at": now,
                },
                or_ignore=True,
            ),
        )
        if vec is not None:
            queue.add(
                shard,
                (
                    f"INSERT OR IGNORE INTO {VEC_TABLE} (chunk_id, vec) VALUES (?, ?)",
                    [cid, vec],
                ),
            )
            stats["vec_done"] += 1
            vec_state = "vec_done"
        else:
            stats["vec_pending"] += 1
            vec_state = "vec_pending"
        queue.add(
            shard,
            (
                "INSERT OR IGNORE INTO ingest_ledger VALUES (?, ?, ?, ?, ?, ?)",
                [h, cid, rec.source, rec.source_id, vec_state, now],
            ),
        )
    queue.flush()
    total = shard.execute("SELECT COUNT(*) AS n FROM chunks")[0]["n"]
    if table_columns(shard, "atlas_manifest"):
        shard.execute(
            'INSERT OR REPLACE INTO atlas_manifest ("key", value) '
            "VALUES ('expected_chunks', ?)",
            [str(total)],
        )
    return stats


def get_watermark(shard, source: str) -> str | None:
    try:
        rows = shard.execute(
            "SELECT watermark FROM ingest_watermarks WHERE source = ?", [source]
        )
    except (RuntimeError, sqlite3.Error):
        # Turso surfaces a missing table as RuntimeError (named HTTP
        # error); the SQLite store raises sqlite3.Error. Both mean
        # "no watermark stored yet", not a failed read.
        return None
    return rows[0]["watermark"] if rows else None


def set_watermark(shard, source: str, watermark: str) -> None:
    for ddl in LEDGER_DDL[:2]:
        shard.execute(ddl)
    shard.execute(
        "INSERT INTO ingest_watermarks VALUES (?, ?, ?) "
        "ON CONFLICT(source) DO UPDATE SET watermark = excluded.watermark, "
        "updated_at = excluded.updated_at",
        [source, watermark, datetime.now(timezone.utc).isoformat()],
    )


# --------------------------------------------------------- GitHub leg


def gh_get(token: str, url: str) -> list:
    req = urllib.request.Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "User-Agent": "atlas-ingestion",
        },
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.loads(resp.read())


def gh_get_all(token: str, url: str, max_pages: int = 200) -> list:
    """All pages of a list endpoint (per_page=100 already in url)."""
    out: list = []
    for page in range(1, max_pages + 1):
        sep = "&" if "?" in url else "?"
        batch = gh_get(token, f"{url}{sep}page={page}")
        out.extend(batch)
        if len(batch) < 100:
            break
    return out


def github_records(
    token: str, repo: str, since: str, max_records: int
) -> tuple[list[Record], str]:
    """Issues/PRs + issue comments updated since the watermark.

    Returns (records, new_watermark). Bounded: at most max_records
    records, oldest-updated first across BOTH endpoints merged, so
    the watermark (= last taken updated_at; `since` is inclusive and
    replay is hash-idempotent) never jumps over unlanded work.

    The pre-pagination shape fetched one page (100) of each endpoint
    and set the watermark to the max of both pages: records capped
    at 200/run regardless of max_records, and issues updated between
    the issues-page end and the comments-page end fell behind the
    watermark unlanded. Fetching every page since the watermark is
    the correctness floor; the backlog shrinks as it advances.
    """
    source = f"github:{repo}"
    issues = gh_get_all(
        token,
        f"https://api.github.com/repos/{repo}/issues"
        f"?state=all&since={since}&sort=updated"
        f"&direction=asc&per_page=100",
    )
    comments = gh_get_all(
        token,
        f"https://api.github.com/repos/{repo}"
        f"/issues/comments?since={since}&sort=updated"
        f"&direction=asc&per_page=100",
    )
    merged = sorted(
        [("issue", it) for it in issues] + [("comment", c) for c in comments],
        key=lambda pair: pair[1]["updated_at"],
    )[:max_records]
    records: list[Record] = []
    watermark = since
    for kind, it in merged:
        watermark = max(watermark, it["updated_at"])
        if kind == "issue":
            label = "pr" if "pull_request" in it else "issue"
            body = (it.get("body") or "").strip()
            text = (
                f"{repo}#{it['number']} [{label}] {it['title']}\n"
                f"{it['html_url']}\n\n{body}"
            )
            records.append(
                Record(
                    source=source,
                    source_id=(f"github:{repo}#{it['number']}:body:{it['updated_at']}"),
                    session_id=f"github:{repo}#{it['number']}",
                    title=it["title"][:200],
                    role="user",
                    text=text,
                    created_at=it["created_at"],
                    updated_at=it["updated_at"],
                )
            )
        else:
            num = it["issue_url"].rstrip("/").split("/")[-1]
            text = (
                f"{repo}#{num} comment by {it['user']['login']}\n"
                f"{it['html_url']}\n\n{it.get('body') or ''}"
            )
            records.append(
                Record(
                    source=source,
                    source_id=(
                        f"github:{repo}#{num}:comment:{it['id']}:{it['updated_at']}"
                    ),
                    session_id=f"github:{repo}#{num}",
                    title=f"{repo}#{num}",
                    role="user",
                    text=text,
                    created_at=it["created_at"],
                    updated_at=it["updated_at"],
                )
            )
    return records, watermark


# ----------------------------------------------------------------- main


def census(shard, content, keyword, repo: str = DEFAULT_REPO) -> dict:
    out = {}
    for name, db in (("shard", shard), ("content", content), ("keyword", keyword)):
        out[name] = db.execute("SELECT COUNT(*) AS n FROM chunks")[0]["n"]
    try:
        rows = shard.execute(
            "SELECT vec_state, COUNT(*) AS n FROM ingest_ledger GROUP BY vec_state"
        )
        out["ledger"] = {r["vec_state"]: r["n"] for r in rows}
    except (RuntimeError, sqlite3.Error):
        out["ledger"] = {}
    # Freshness read-back: counts alone cannot show whether the hourly
    # loop is current; the stored watermark can (cycle-4 lane 1).
    out["watermark"] = get_watermark(shard, f"github:{repo}")
    return out


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["census", "run"])
    p.add_argument("--repo", default=DEFAULT_REPO)
    p.add_argument("--shard", default=DEFAULT_SHARD)
    p.add_argument("--content", default=DEFAULT_CONTENT)
    p.add_argument("--keyword", default=DEFAULT_KEYWORD)
    p.add_argument("--since", default=None, help="override watermark (ISO8601 Z)")
    # Default matches the hourly workflow bound (atlas-ingestion.yml);
    # a stale 200 here made manual runs drain at 1/5 the hosted rate.
    p.add_argument("--max-records", type=int, default=1000)
    p.add_argument("--dry-run", action="store_true")
    args = p.parse_args(argv)

    platform = os.environ.get("ATLAS_TURSO_PLATFORM_TOKEN", "")
    token = os.environ.get("ATLAS_TURSO_TOKEN", "")
    if platform:
        shard = Turso(shard_host(args.shard), mint_write_token(platform, args.shard))
        content = Turso(
            shard_host(args.content), mint_write_token(platform, args.content)
        )
        keyword = Turso(
            shard_host(args.keyword), mint_write_token(platform, args.keyword)
        )
    elif token:
        shard = Turso(shard_host(args.shard), token)
        content = Turso(shard_host(args.content), token)
        keyword = Turso(shard_host(args.keyword), token)
    else:
        print("ATLAS_TURSO_PLATFORM_TOKEN / ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2

    if args.command == "census":
        print(json.dumps(census(shard, content, keyword, args.repo)))
        return 0

    gh_token = os.environ.get("GITHUB_TOKEN", "")
    if not gh_token:
        print("GITHUB_TOKEN not set", file=sys.stderr)
        return 2
    source = f"github:{args.repo}"
    since = args.since or get_watermark(shard, source) or DEFAULT_SINCE
    records, watermark = github_records(gh_token, args.repo, since, args.max_records)
    stats = land(records, shard, content, keyword, dry_run=args.dry_run)
    if not args.dry_run and records:
        # Never regress: a --since recovery replay of an older window
        # must not rewind the stored watermark.
        stored = get_watermark(shard, source)
        if stored:
            watermark = max(watermark, stored)
        set_watermark(shard, source, watermark)
    print(
        json.dumps(
            {
                "source": source,
                "since": since,
                "watermark": watermark,
                "dry_run": args.dry_run,
                **stats,
            }
        )
    )
    print(json.dumps(census(shard, content, keyword, args.repo)))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
