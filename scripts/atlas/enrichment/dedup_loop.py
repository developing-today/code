#!/usr/bin/env python3
"""Atlas dedup loop scheduling (#37138, dedup lane).

Hosted, bounded, idempotent, $0: the deterministic scorer in
pkgs/atlas-search/tools/dedup_batch.py (exact/normalized hashing +
word-shingle MinHash-style bottom-k blocking, Jaccard/containment)
run on a schedule over atlas-core-internal-content. No model is
called at all -- no GCP/Gemini, no Workers AI -- so there is no
batch submit/retrieve leg; a run is fetch -> score in-process ->
write stamped decisions, counts only in the output.

Sensitivity is the hard rule, enforced in SQL per chunk: only
`shareable` / `personal` chunks are ever leased to this hosted job.
`secret`, `sensitive`, `secret-bearing`, `local-only`, unknown/NULL
and `excluded_personal_life` chunks are never fetched (their text
never reaches the runner), never scored here, and never stamped;
secret-tier dedup remains a local-only operation
(dedup_batch.py --allow-secret-tier on the seat).

Idempotency / constant operation:
- atlas_dedup_state stamps every leased chunk
  (scorer_version, chunk_id); the lease query anti-joins it, oldest
  first, so each scheduled run takes the next unscanned batch and
  newly ingested chunks are picked up automatically.
- atlas_dedup_decisions is INSERT OR IGNORE on
  (scorer_version, canonical_id, duplicate_id): rerunning a batch
  records zero new decisions. A merge is a link, never a delete
  (keep-all / provenance rule); near-duplicates queue for review.
- A bounded context window of already-scanned eligible chunks
  immediately before the batch is scored alongside it so duplicates
  straddling a batch boundary are still caught; only decisions
  touching a newly leased chunk are recorded, and only newly leased
  chunks are stamped. Full cross-corpus candidate generation
  (sketch index over all chunks) is the follow-on, not this loop.
- atlas_dedup_runs ledgers each run (counts, cost_usd=0).

Secrets arrive by environment only, fetched per run over Actions
OIDC from the Secrets Door (name:
turso.atlas-core-internal-content-token). Values are never logged.

Operator-script argument contract (#3352): the whole command line is
declared below and parsed strictly before any network or write step.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_REPO = _HERE.parents[2]
for _p in (_HERE, _REPO / "pkgs" / "atlas-search" / "tools"):
    if str(_p) not in sys.path:
        sys.path.insert(0, str(_p))

from dedup_batch import SCORER_VERSION, decide  # noqa: E402
from enrich import Turso, eligible, shard_host  # noqa: E402

DEFAULT_DB = "atlas-core-internal-content"
ELIGIBLE_SQL = "sensitivity IN ('shareable','personal')"
MAX_CHUNKS_CAP = 100_000
MAX_CONTEXT_CAP = 20_000
PAGE = 5_000
INSERT_ROWS = 500

DDL = [
    """CREATE TABLE IF NOT EXISTS atlas_dedup_decisions(
      scorer_version TEXT NOT NULL, canonical_id INTEGER NOT NULL,
      duplicate_id INTEGER NOT NULL, decision TEXT NOT NULL,
      reason TEXT NOT NULL, score REAL NOT NULL, jaccard REAL,
      containment REAL, canonical_hash TEXT, duplicate_hash TEXT,
      store TEXT, decided_at TEXT,
      PRIMARY KEY(scorer_version, canonical_id, duplicate_id))""",
    """CREATE TABLE IF NOT EXISTS atlas_dedup_state(
      scorer_version TEXT NOT NULL, chunk_id INTEGER NOT NULL,
      content_hash TEXT, run_id TEXT NOT NULL, scanned_at TEXT NOT NULL,
      PRIMARY KEY(scorer_version, chunk_id))""",
    """CREATE TABLE IF NOT EXISTS atlas_dedup_runs(
      run_id TEXT PRIMARY KEY, scorer_version TEXT NOT NULL,
      started_at TEXT NOT NULL, finished_at TEXT, scanned INTEGER,
      exact_dups INTEGER, near_dups INTEGER, new_decisions INTEGER,
      remaining_after INTEGER, cost_usd REAL NOT NULL,
      provider TEXT NOT NULL)""",
]

DECISION_COLS = [
    "scorer_version",
    "canonical_id",
    "duplicate_id",
    "decision",
    "reason",
    "score",
    "jaccard",
    "containment",
    "canonical_hash",
    "duplicate_hash",
    "store",
    "decided_at",
]
STATE_COLS = ["scorer_version", "chunk_id", "content_hash", "run_id", "scanned_at"]


def build_insert(
    table: str, cols: list[str], rows: list[list], returning: str
) -> tuple[str, list]:
    """Multi-row INSERT OR IGNORE ... RETURNING (idempotent writes)."""
    one = "(" + ",".join("?" * len(cols)) + ")"
    sql = (
        f"INSERT OR IGNORE INTO {table} ({','.join(cols)}) VALUES "
        + ",".join(one for _ in rows)
        + f" RETURNING {returning}"
    )
    return sql, [v for row in rows for v in row]


def filter_decisions(decisions: list[dict], new_ids: set) -> list[dict]:
    """Keep only decisions touching a newly leased chunk.

    Context-vs-context pairs were already decided when those chunks
    were leased; re-recording them would be a no-op write at best.
    """
    return [
        d
        for d in decisions
        if d["canonical_id"] in new_ids or d["duplicate_id"] in new_ids
    ]


def summarize(decisions: list[dict]) -> dict:
    return {
        "exact_dups": sum(1 for d in decisions if d["reason"] == "exact_content_hash"),
        "normalized_dups": sum(
            1 for d in decisions if d["reason"] == "normalized_identical"
        ),
        "near_dups": sum(1 for d in decisions if d["decision"] == "queue_review"),
        "merge_link": sum(1 for d in decisions if d["decision"] == "merge_link"),
    }


def execute_retry(
    db, sql: str, args: list | None = None, attempts: int = 3
) -> list[dict]:
    """Retry transient store errors; every write here is idempotent."""
    delay = 5
    for attempt in range(attempts):
        try:
            return db.execute(sql, args)
        except Exception:
            if attempt == attempts - 1:
                raise
            time.sleep(delay)
            delay *= 3
    raise AssertionError("unreachable")


def census(db) -> dict:
    sens = {
        str(r["sensitivity"]): r["n"]
        for r in execute_retry(
            db, "SELECT sensitivity, COUNT(*) AS n FROM chunks GROUP BY sensitivity"
        )
    }
    out = {
        "sensitivity": sens,
        "eligible": sens.get("shareable", 0) + sens.get("personal", 0),
    }
    try:
        out["stamped"] = execute_retry(
            db,
            "SELECT COUNT(*) AS n FROM atlas_dedup_state WHERE scorer_version = ?",
            [SCORER_VERSION],
        )[0]["n"]
    except Exception:
        out["stamped"] = 0
    out["remaining"] = out["eligible"] - out["stamped"]
    try:
        out["decisions"] = {
            r["decision"]: r["n"]
            for r in execute_retry(
                db,
                "SELECT decision, COUNT(*) AS n FROM atlas_dedup_decisions "
                "WHERE scorer_version = ? GROUP BY decision",
                [SCORER_VERSION],
            )
        }
    except Exception:
        out["decisions"] = {}
    return out


def lease_batch(db, max_chunks: int) -> list[dict]:
    """Oldest unstamped eligible chunks; secret tiers never fetched."""
    rows: list[dict] = []
    cursor = 0
    while len(rows) < max_chunks:
        page = execute_retry(
            db,
            f"""
            SELECT c.id, c.content_hash, c.text, c.sensitivity
            FROM chunks c
            WHERE c.{ELIGIBLE_SQL} AND c.id > ?
              AND NOT EXISTS (SELECT 1 FROM atlas_dedup_state s
                              WHERE s.scorer_version = ?
                                AND s.chunk_id = c.id)
            ORDER BY c.id LIMIT ?""",
            [cursor, SCORER_VERSION, min(PAGE, max_chunks - len(rows))],
        )
        if not page:
            break
        rows.extend(page)
        cursor = page[-1]["id"]
    return rows


def fetch_context(db, before_id: int, context: int) -> list[dict]:
    if context <= 0:
        return []
    return execute_retry(
        db,
        f"""
        SELECT id, content_hash, text, sensitivity FROM chunks
        WHERE {ELIGIBLE_SQL} AND id < ?
        ORDER BY id DESC LIMIT ?""",
        [before_id, context],
    )


def run_batch(
    db, max_chunks: int, context: int, dry_run: bool, store: str = DEFAULT_DB
) -> dict:
    started = datetime.now(timezone.utc)
    run_id = f"dedup-{started.strftime('%Y%m%dT%H%M%SZ')}-{SCORER_VERSION}"
    if not dry_run:
        for ddl in DDL:
            execute_retry(db, ddl)
    leased = (
        lease_batch(db, max_chunks)
        if not dry_run
        else execute_retry(
            db,
            f"""
        SELECT id, content_hash, text, sensitivity FROM chunks
        WHERE {ELIGIBLE_SQL} ORDER BY id LIMIT ?""",
            [max_chunks],
        )
    )
    # Belt and braces: SQL already filters; anything ineligible that
    # somehow arrives is neither scored nor stamped by the hosted job.
    batch = [r for r in leased if eligible(r["sensitivity"])]
    skipped_ineligible = len(leased) - len(batch)
    new_ids = {r["id"] for r in batch}
    ctx = fetch_context(db, min(new_ids), context) if batch and not dry_run else []
    ctx = [r for r in ctx if eligible(r["sensitivity"]) and r["id"] not in new_ids]
    records = [
        {**r, "store": store} for r in ctx + batch if str(r.get("text") or "").strip()
    ]
    skipped_empty = len(batch) - sum(
        1 for r in batch if str(r.get("text") or "").strip()
    )
    decisions, counts = decide(records) if records else ([], {})
    decisions = filter_decisions(decisions, new_ids)
    summary = summarize(decisions)
    stamp = datetime.now(timezone.utc).isoformat(timespec="seconds")
    new_decisions = 0
    stamped = 0
    if not dry_run:
        for i in range(0, len(decisions), INSERT_ROWS):
            rows = [
                [
                    d["scorer_version"],
                    d["canonical_id"],
                    d["duplicate_id"],
                    d["decision"],
                    d["reason"],
                    d["score"],
                    d["jaccard"],
                    d["containment"],
                    d["canonical_hash"],
                    d["duplicate_hash"],
                    d.get("store") or store,
                    stamp,
                ]
                for d in decisions[i : i + INSERT_ROWS]
            ]
            sql, args = build_insert(
                "atlas_dedup_decisions", DECISION_COLS, rows, "duplicate_id"
            )
            new_decisions += len(execute_retry(db, sql, args))
        for i in range(0, len(batch), INSERT_ROWS):
            rows = [
                [SCORER_VERSION, r["id"], r.get("content_hash"), run_id, stamp]
                for r in batch[i : i + INSERT_ROWS]
            ]
            sql, args = build_insert("atlas_dedup_state", STATE_COLS, rows, "chunk_id")
            stamped += len(execute_retry(db, sql, args))
    after = census(db)
    report = {
        "run_id": run_id,
        "scorer_version": SCORER_VERSION,
        "dry_run": dry_run,
        "scanned": len(batch),
        "context_scored": len(ctx),
        "skipped_empty": skipped_empty,
        "skipped_ineligible": skipped_ineligible,
        **summary,
        "candidate_decisions": len(decisions),
        "new_decisions": new_decisions,
        "already_recorded": len(decisions) - new_decisions,
        "stamped": stamped,
        "clusters": counts.get("clusters", 0),
        "qualifying_pairs": counts.get("qualifying_pairs", 0),
        "eligible_total": after["eligible"],
        "remaining": after["remaining"],
        "cost_usd": 0.0,
        "provider": "deterministic-local",
    }
    if not dry_run:
        execute_retry(
            db,
            """INSERT OR IGNORE INTO atlas_dedup_runs VALUES
            (?,?,?,?,?,?,?,?,?,?,?)""",
            [
                run_id,
                SCORER_VERSION,
                started.isoformat(timespec="seconds"),
                stamp,
                len(batch),
                summary["exact_dups"] + summary["normalized_dups"],
                summary["near_dups"],
                new_decisions,
                after["remaining"],
                0.0,
                "deterministic-local",
            ],
        )
    return report


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("command", choices=["census", "run"])
    p.add_argument("--db", default=DEFAULT_DB)
    p.add_argument("--max-chunks", type=int, default=30_000)
    p.add_argument("--context", type=int, default=5_000)
    p.add_argument("--dry-run", action="store_true")
    args = p.parse_args(argv)
    if not 1 <= args.max_chunks <= MAX_CHUNKS_CAP:
        p.error(f"--max-chunks must be 1..{MAX_CHUNKS_CAP}")
    if not 0 <= args.context <= MAX_CONTEXT_CAP:
        p.error(f"--context must be 0..{MAX_CONTEXT_CAP}")
    token = os.environ.get("ATLAS_TURSO_TOKEN", "")
    if not token:
        print("ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2
    db = Turso(shard_host(args.db), token)
    if args.command == "census":
        print(json.dumps({"db": args.db, **census(db)}))
    else:
        print(
            json.dumps(
                run_batch(
                    db, args.max_chunks, args.context, args.dry_run, store=args.db
                ),
                indent=2,
            )
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
