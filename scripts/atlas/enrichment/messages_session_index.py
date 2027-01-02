#!/usr/bin/env python3
"""messages(session_id) index migration for Atlas content stores (#37138).

Verified 2027-01-02 on atlas-core-internal-content: 644,250 messages,
only the primary-key autoindex, and
`EXPLAIN QUERY PLAN SELECT id FROM messages WHERE session_id=?`
answers `SCAN messages`. Every session-scoped enrichment fetch
(classify, tagging head-text, session summaries) therefore rescans
the whole table per lease. Two earlier CREATE INDEX attempts failed
hosted-side (502 / >120s timeout, rolled back) under parallel-lane
contention, so this migration is built for that failure shape:

- check-first: if idx_messages_session_id already exists, report the
  query plan and exit 0 (idempotent; safe in a constant loop);
- long client timeout (default 900s) on the DDL request;
- on 502/503/504 or client timeout, poll sqlite_master: the server
  may commit after the client gives up, and a retry must not stack
  a second build on a live one;
- verify after: index row present AND the plan reads
  `SEARCH messages USING INDEX idx_messages_session_id`.

Dry-run by default; --apply executes. Token arrives by environment
only (ATLAS_TURSO_TOKEN, fetched by name:
turso.atlas-core-internal-content-token). Output is counts/plans
only, never message content. Canonical DDL also lives in
pkgs/atlas-search/schema/messages_session_index_v1.sql so new
shards are born indexed.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request

from enrich import Turso, shard_host

INDEX_NAME = "idx_messages_session_id"
DDL = f"CREATE INDEX IF NOT EXISTS {INDEX_NAME} ON messages (session_id)"
PLAN_SQL = "EXPLAIN QUERY PLAN SELECT id FROM messages WHERE session_id = ?"
DEFAULT_DB = "atlas-core-internal-content"


class LongTurso(Turso):
    """Turso pipeline client with a caller-chosen timeout (the DDL
    build over ~644k rows outlives enrich.Turso's 60s default)."""

    def __init__(self, host: str, token: str, timeout: float = 900.0):
        super().__init__(host, token)
        self.timeout = timeout

    def execute(self, sql: str, args: list | None = None) -> list[dict]:
        stmt: dict = {"sql": sql}
        if args:
            stmt["args"] = [self._arg(a) for a in args]
        body = json.dumps(
            {"requests": [{"type": "execute", "stmt": stmt}, {"type": "close"}]}
        ).encode()
        req = urllib.request.Request(
            self.url,
            data=body,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
        )
        with urllib.request.urlopen(req, timeout=self.timeout) as resp:
            payload = json.loads(resp.read())
        result = payload["results"][0]
        if result["type"] == "error":
            raise RuntimeError(f"turso error: {result['error'].get('message')}")
        res = result["response"]["result"]
        cols = [c["name"] for c in res["cols"]]
        return [
            {cols[i]: self._val(cell) for i, cell in enumerate(row)}
            for row in res["rows"]
        ]


def index_present(db) -> bool:
    rows = db.execute(
        "SELECT name FROM sqlite_master WHERE type = 'index' AND name = ?",
        [INDEX_NAME],
    )
    return bool(rows)


def plan_detail(db, session_id: str) -> str:
    rows = db.execute(PLAN_SQL, [session_id])
    return "; ".join(str(r["detail"]) for r in rows)


def plan_uses_index(detail: str) -> bool:
    return f"USING INDEX {INDEX_NAME}" in detail or (
        f"USING COVERING INDEX {INDEX_NAME}" in detail
    )


def sample_session_id(db) -> str:
    rows = db.execute(
        "SELECT session_id FROM messages WHERE session_id IS NOT NULL LIMIT 1"
    )
    if not rows:
        raise RuntimeError("messages table is empty; nothing to index-check")
    return str(rows[0]["session_id"])


def apply_index(
    db, attempts: int = 3, poll_seconds: float = 30.0, sleep=time.sleep
) -> str:
    """Create the index, tolerating hosted 502/timeout by polling for
    a server-side commit before any retry. Returns how it landed."""
    for attempt in range(1, attempts + 1):
        try:
            db.execute(DDL)
            return f"created (attempt {attempt})"
        except (urllib.error.HTTPError, TimeoutError, OSError) as exc:
            code = getattr(exc, "code", None)
            if code is not None and code not in (502, 503, 504):
                raise
            # The build may still commit server-side; poll before retry.
            for _ in range(10):
                sleep(poll_seconds)
                try:
                    if index_present(db):
                        return f"committed server-side after attempt {attempt} error"
                except Exception:
                    continue
            if attempt == attempts:
                raise
    raise RuntimeError("unreachable")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--db", default=DEFAULT_DB)
    ap.add_argument(
        "--apply",
        action="store_true",
        help="execute the DDL (default: dry-run report only)",
    )
    ap.add_argument("--timeout", type=float, default=900.0)
    args = ap.parse_args(argv)

    token = os.environ.get("ATLAS_TURSO_TOKEN", "")
    if not token:
        print(
            "ATLAS_TURSO_TOKEN is required (fetch by name, never log it)",
            file=sys.stderr,
        )
        return 2
    db = LongTurso(shard_host(args.db), token, timeout=args.timeout)
    sid = sample_session_id(db)
    before = plan_detail(db, sid)
    present = index_present(db)
    print(f"db={args.db} index_present={present} plan_before={before!r}")
    if present:
        ok = plan_uses_index(before)
        print(f"already indexed; plan_uses_index={ok}")
        return 0 if ok else 1
    if not args.apply:
        print(f"dry-run: would execute: {DDL}")
        return 0
    print(apply_index(db))
    after = plan_detail(db, sid)
    print(f"plan_after={after!r}")
    if not (index_present(db) and plan_uses_index(after)):
        print("verification failed: index or plan not as expected", file=sys.stderr)
        return 1
    print("verified: SEARCH via idx_messages_session_id")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
