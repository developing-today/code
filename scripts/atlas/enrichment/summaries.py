#!/usr/bin/env python3
"""Atlas record summaries — after-the-fact enrichment lane (#37138).

Session mode (the scheduled loop's mode since cycle 3, 2027-01-02)
batch-summarizes whole sessions that lack a summary and writes the
result to `atlas_session_summaries`, stamped with model and prompt
version. Message text is assembled per session through the
`idx_messages_session_id` index (PR #37216; plan verified
`SEARCH messages USING INDEX idx_messages_session_id`), bounded
head+tail so one long session cannot blow the neuron cap.
Chunk mode (the original lane) writes `task='summary'` rows in
`enrichment_records`; it stays available via `--mode chunk`.
Both modes are idempotent anti-joins: records already summarized
at the current prompt version are leased out, so the scheduled
hosted loop resumes where the last run stopped and new records
are picked up automatically.

Sensitivity routing matches enrich.py: only `shareable` / `personal`
(legacy) or `public` / `internal` (canonical) records are ever sent
to a hosted model. Session mode gates on BOTH `sessions.sensitivity`
and `session_labels.sensitivity` in SQL and re-checks both in
Python before any provider call; `local-only`/`private`,
`secret-bearing`/`sensitive`, unknown/NULL sessions are never
leased, and a secret-tier store is refused outright.

Provider: Workers AI via the `cf` CLI only (wrangler is banned),
model @cf/ibm-granite/granite-4.0-h-micro — the cheapest credible
text-generation model in the catalog at check time (2027-01-02:
$0.017/M input, $0.112/M output tokens). No GCP/Gemini spend.
Neuron re-cut (cycle 3): summaries get at most 2,500/day of the
10,000/day free allocation, so the 6-hourly loop reserves at most
625 neurons/run (see doc/fleet-schedule-registry.md); estimated
neurons are reserved before each call and actual usage.neurons
from the provider response is recorded per row. Cap exhaustion
stops leasing cleanly.

Secrets arrive by environment only (ATLAS_TURSO_TOKEN,
CLOUDFLARE_API_TOKEN, CLOUDFLARE_ACCOUNT_ID), fetched by name:
turso.atlas-core-internal-content-token and
cloudflare.api-token-web-search (verified to run Workers AI
inference 2027-01-02). Values are never logged; output is counts
only, never chunk content or summaries.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime, timezone

from enrich import Turso, eligible, shard_host

MODEL_ID = "@cf/ibm-granite/granite-4.0-h-micro"
PROMPT_VERSION = "summary-v1"
SESSION_PROMPT_VERSION = "session-summary-v1"
DEFAULT_DB = "atlas-core-internal-content"
MAX_INPUT_CHARS = 3500
MAX_SESSION_INPUT_CHARS = 6000
MAX_MESSAGE_CHARS = 900
MAX_MESSAGES_PER_SESSION = 200
ELIGIBLE_SQL = "('shareable','personal','public','internal')"
# Cycle-3 neuron re-cut: 2,500/day max for summaries, 4 runs/day.
MAX_NEURONS_PER_RUN_DEFAULT = 625.0
SESSION_DDL = """CREATE TABLE IF NOT EXISTS atlas_session_summaries (
  session_id TEXT NOT NULL,
  summary TEXT NOT NULL,
  sensitivity TEXT NOT NULL,
  label_sensitivity TEXT NOT NULL,
  model_id TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  neurons REAL NOT NULL,
  message_count INTEGER NOT NULL,
  input_chars INTEGER NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (session_id, prompt_version, model_id))"""
# Observed 2027-01-02: ~0.29 neurons for 81 tokens (~3.6 / 1k).
# Reserve at 6 neurons / 1k estimated tokens (~1.7x observed) so
# the free-allocation cap binds before billing.
NEURONS_PER_KTOK_RESERVE = 6.0

TASK = "summary"
TASK_VERSION = 1
SCHEMA_HASH = hashlib.sha256(
    f"{TASK}|{PROMPT_VERSION}|{MODEL_ID}".encode()
).hexdigest()[:16]
# Same DDL as enrich.py (shared table); IF NOT EXISTS makes the two
# lanes order-independent.
from enrich import DDL  # noqa: E402

SYSTEM_PROMPT = (
    "You summarize Atlas records for a search index. Reply with only a "
    "factual 1-2 sentence summary of what the record says, was done, or "
    "was decided. No preamble, no markdown, no speculation beyond the text."
)
SESSION_SYSTEM_PROMPT = (
    "You summarize Atlas conversation sessions for a search index. "
    "Reply with only a factual 2-3 sentence summary of what was asked, "
    "done, or decided in the session. No preamble, no markdown, no "
    "speculation beyond the text."
)


def chunk_input(text: str | None) -> str:
    """Bounded chunk text for the model."""
    return (text or "").strip()[:MAX_INPUT_CHARS]


def session_eligible(row: dict) -> bool:
    """Both sensitivity stamps must be hosted-eligible."""
    return eligible(row.get("sensitivity")) and eligible(row.get("label_sensitivity"))


def session_input(title: str | None, messages: list[dict]) -> str:
    """Bounded session text: title + role-tagged messages, head+tail.

    Each message is truncated, then the whole assembly is capped at
    MAX_SESSION_INPUT_CHARS keeping the first 2/3 and last 1/3 so
    both the ask and the outcome survive in long sessions.
    """
    parts = []
    if title and title.strip():
        parts.append(f"Title: {title.strip()[:200]}")
    for msg in messages:
        text = " ".join((msg.get("text") or "").split())
        if text:
            role = (msg.get("role") or "message").strip()[:20]
            parts.append(f"{role}: {text[:MAX_MESSAGE_CHARS]}")
    joined = "\n".join(parts)
    if len(joined) <= MAX_SESSION_INPUT_CHARS:
        return joined
    head = MAX_SESSION_INPUT_CHARS * 2 // 3
    tail = MAX_SESSION_INPUT_CHARS - head - len("\n[...]\n")
    return joined[:head] + "\n[...]\n" + joined[-tail:]


def job_id(content_hash: str) -> str:
    raw = f"{content_hash}|{TASK}|{TASK_VERSION}|{MODEL_ID}|{SCHEMA_HASH}"
    return hashlib.sha256(raw.encode()).hexdigest()


def est_neurons(text: str) -> float:
    tokens = max(1, len(text) // 4) + 120  # + system prompt / output
    return tokens * NEURONS_PER_KTOK_RESERVE / 1000.0


def valid_summary(text: str) -> str | None:
    cleaned = " ".join((text or "").split()).strip().strip('"')
    if not (20 <= len(cleaned) <= 700):
        return None
    lowered = cleaned.lower()
    for prefix in ("summary:", "here is", "here's", "the session record"):
        if lowered.startswith(prefix):
            cleaned = cleaned[len(prefix) :].lstrip(" :")
            break
    return cleaned if len(cleaned) >= 20 else None


def cf_summarize(text: str, system: str = SYSTEM_PROMPT) -> tuple[str, float]:
    """One Workers AI call through the cf CLI; returns (summary, neurons)."""
    body = {
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": text},
        ],
        "max_tokens": 120,
        "temperature": 0.2,
    }
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as fh:
        json.dump(body, fh)
        path = fh.name
    try:
        proc = subprocess.run(
            ["cf", "ai", "run", MODEL_ID, "--body", f"@{path}"],
            capture_output=True,
            text=True,
            timeout=180,
            env=os.environ.copy(),
        )
    finally:
        os.unlink(path)
    if proc.returncode != 0:
        raise RuntimeError(
            f"cf ai run failed rc={proc.returncode}: "
            f"{(proc.stderr or proc.stdout)[:300]}"
        )
    payload = json.loads(proc.stdout)
    choices = payload.get("choices") or []
    content = ""
    if choices:
        msg = choices[0].get("message") or {}
        content = msg.get("content") or choices[0].get("text") or ""
    summary = valid_summary(content)
    if summary is None:
        raise RuntimeError("model returned an unusable summary")
    neurons = float((payload.get("usage") or {}).get("neurons") or 0.0)
    return summary, neurons


def census(db: Turso) -> dict:
    rows = db.execute(
        "SELECT sensitivity, COUNT(*) AS n FROM chunks GROUP BY sensitivity"
    )
    out = {str(r["sensitivity"]): r["n"] for r in rows}
    eligible_total = sum(n for s_, n in out.items() if eligible(s_))
    try:
        done = db.execute(
            "SELECT COUNT(*) AS n FROM enrichment_records "
            "WHERE task = ? AND task_version = ? AND schema_hash = ?",
            [TASK, TASK_VERSION, SCHEMA_HASH],
        )[0]["n"]
    except RuntimeError:
        done = 0
    out["eligible"] = eligible_total
    out["summarized"] = done
    out["remaining_eligible"] = eligible_total - done
    out.update(census_sessions(db))
    return out


def _table_exists(db: Turso, name: str) -> bool:
    return bool(
        db.execute(
            "SELECT name FROM sqlite_master WHERE type='table' AND name=?", [name]
        )
    )


def census_sessions(db: Turso) -> dict:
    """Session-level coverage + sensitivity violations + index plan."""
    eligible_sessions = db.execute(
        f"""SELECT COUNT(*) AS n FROM sessions s
            JOIN session_labels l ON l.session_id = s.id
            WHERE s.sensitivity IN {ELIGIBLE_SQL}
              AND l.sensitivity IN {ELIGIBLE_SQL}"""
    )[0]["n"]
    out = {
        "eligible_sessions": eligible_sessions,
        "session_summarized": 0,
        "session_remaining_eligible": eligible_sessions,
        "session_violations": 0,
        "session_neurons_total": 0.0,
    }
    plan = db.execute(
        "EXPLAIN QUERY PLAN SELECT id FROM messages WHERE session_id = ?",
        ["census-probe"],
    )
    out["messages_session_index"] = any(
        "idx_messages_session_id" in str(r.get("detail", "")) for r in plan
    )
    if _table_exists(db, "atlas_session_summaries"):
        row = db.execute(
            """SELECT COUNT(*) AS n, COALESCE(SUM(neurons),0) AS neurons
               FROM atlas_session_summaries
               WHERE prompt_version = ? AND model_id = ?""",
            [SESSION_PROMPT_VERSION, MODEL_ID],
        )[0]
        out["session_summarized"] = row["n"]
        out["session_neurons_total"] = round(float(row["neurons"]), 3)
        out["session_remaining_eligible"] = eligible_sessions - row["n"]
        out["session_violations"] = db.execute(
            f"""SELECT COUNT(*) AS n FROM atlas_session_summaries a
                LEFT JOIN sessions s ON s.id = a.session_id
                LEFT JOIN session_labels l ON l.session_id = a.session_id
                WHERE a.sensitivity NOT IN {ELIGIBLE_SQL}
                   OR a.label_sensitivity NOT IN {ELIGIBLE_SQL}
                   OR s.id IS NULL OR l.session_id IS NULL
                   OR s.sensitivity NOT IN {ELIGIBLE_SQL}
                   OR s.sensitivity IS NULL
                   OR l.sensitivity NOT IN {ELIGIBLE_SQL}
                   OR l.sensitivity IS NULL"""
        )[0]["n"]
    return out


SESSION_LEASE_SQL = f"""
SELECT s.id AS session_id, s.title, s.sensitivity,
       l.sensitivity AS label_sensitivity
FROM sessions s
JOIN session_labels l ON l.session_id = s.id
WHERE s.sensitivity IN {ELIGIBLE_SQL}
  AND l.sensitivity IN {ELIGIBLE_SQL}
  AND NOT EXISTS (
    SELECT 1 FROM atlas_session_summaries a
    WHERE a.session_id = s.id
      AND a.prompt_version = ? AND a.model_id = ?)
ORDER BY s.created_at ASC, s.id ASC
LIMIT ?"""


def lease_sessions(db: Turso, limit: int) -> list[dict]:
    if not _table_exists(db, "atlas_session_summaries"):
        # Pre-first-run store: same dual gate, no anti-join table yet.
        return db.execute(
            SESSION_LEASE_SQL.replace(
                """  AND NOT EXISTS (
    SELECT 1 FROM atlas_session_summaries a
    WHERE a.session_id = s.id
      AND a.prompt_version = ? AND a.model_id = ?)
""",
                "",
            ),
            [limit],
        )
    return db.execute(SESSION_LEASE_SQL, [SESSION_PROMPT_VERSION, MODEL_ID, limit])


def fetch_messages(db: Turso, session_id: str) -> list[dict]:
    """Per-session messages via idx_messages_session_id, bounded."""
    return db.execute(
        """SELECT seq, role, substr(text, 1, ?) AS text FROM messages
           WHERE session_id = ? ORDER BY seq ASC, id ASC LIMIT ?""",
        [MAX_MESSAGE_CHARS, session_id, MAX_MESSAGES_PER_SESSION],
    )


def lease(db: Turso, limit: int, dry_run: bool) -> list[dict]:
    if dry_run:
        return db.execute(
            """SELECT content_hash, text, sensitivity FROM chunks
               WHERE sensitivity IN ('shareable','personal','public','internal')
                 AND LENGTH(text) >= 200
               ORDER BY id ASC LIMIT ?""",
            [limit],
        )
    return db.execute(
        """SELECT c.content_hash, c.text, c.sensitivity FROM chunks c
           WHERE c.sensitivity IN ('shareable','personal','public','internal')
             AND LENGTH(c.text) >= 200
             AND NOT EXISTS (
               SELECT 1 FROM enrichment_records e
               WHERE e.content_hash = c.content_hash
                 AND e.task = ? AND e.task_version = ?
                 AND e.schema_hash = ?)
           ORDER BY c.id ASC LIMIT ?""",
        [TASK, TASK_VERSION, SCHEMA_HASH, limit],
    )


def run_sessions(args, db: Turso) -> dict:
    if not args.dry_run:
        db.execute(SESSION_DDL)
    stats = {
        "mode": "session",
        "leased": 0,
        "done": 0,
        "failed": 0,
        "empty": 0,
        "refused_sensitivity": 0,
        "skipped_cap": 0,
        "neurons_actual": 0.0,
        "neurons_reserved": 0.0,
        "readback": 0,
    }
    # Lease extra candidates so empty sessions cannot stall the head.
    candidates = lease_sessions(db, args.max_jobs * 3)
    with ThreadPoolExecutor(max_workers=args.parallel) as pool:
        fetched = list(
            pool.map(lambda r: fetch_messages(db, r["session_id"]), candidates)
        )
    jobs = []
    for row, messages in zip(candidates, fetched):
        if stats["leased"] >= args.max_jobs:
            break
        if not session_eligible(row):  # SQL already gates; re-check
            stats["refused_sensitivity"] += 1
            continue
        text = session_input(row.get("title"), messages)
        if len(text) < 200:
            stats["empty"] += 1
            continue
        reserve = est_neurons(text)
        if stats["neurons_reserved"] + reserve > args.max_neurons_per_run:
            stats["skipped_cap"] += 1
            break
        stats["neurons_reserved"] += reserve
        stats["leased"] += 1
        jobs.append((row, text, len(messages)))
    if args.dry_run:
        return stats

    def work(job):
        row, text, n_msgs = job
        summary, neurons = cf_summarize(text, SESSION_SYSTEM_PROMPT)
        return row, text, n_msgs, summary, neurons

    done_ids = []
    with ThreadPoolExecutor(max_workers=args.parallel) as pool:
        futures = {pool.submit(work, job): job for job in jobs}
        for fut in as_completed(futures):
            try:
                row, text, n_msgs, summary, neurons = fut.result()
            except Exception as exc:  # provider/transport/validation
                stats["failed"] += 1
                print(
                    json.dumps(
                        {"failed": type(exc).__name__, "detail": str(exc)[:200]}
                    ),
                    file=sys.stderr,
                )
                continue
            db.execute(
                """INSERT OR IGNORE INTO atlas_session_summaries
                   (session_id, summary, sensitivity, label_sensitivity,
                    model_id, prompt_version, neurons, message_count,
                    input_chars, created_at)
                   VALUES (?,?,?,?,?,?,?,?,?,?)""",
                [
                    row["session_id"],
                    summary,
                    row["sensitivity"],
                    row["label_sensitivity"],
                    MODEL_ID,
                    SESSION_PROMPT_VERSION,
                    neurons,
                    n_msgs,
                    len(text),
                    datetime.now(timezone.utc).isoformat(),
                ],
            )
            stats["done"] += 1
            stats["neurons_actual"] += neurons
            done_ids.append(row["session_id"])
    if done_ids:  # read-back: rows actually present after the writes
        ph = ",".join("?" * len(done_ids))
        stats["readback"] = db.execute(
            f"""SELECT COUNT(*) AS n FROM atlas_session_summaries
                WHERE prompt_version = ? AND model_id = ?
                  AND session_id IN ({ph})""",
            [SESSION_PROMPT_VERSION, MODEL_ID, *done_ids],
        )[0]["n"]
    return stats


def run(args) -> dict:
    if "secret" in args.db:
        raise SystemExit("refusing secret-tier store for hosted summaries")
    db = Turso(shard_host(args.db), os.environ["ATLAS_TURSO_TOKEN"])
    if args.mode == "session":
        return run_sessions(args, db)
    if not args.dry_run:
        for ddl in DDL:
            db.execute(ddl)
    stats = {
        "mode": "chunk",
        "leased": 0,
        "done": 0,
        "failed": 0,
        "empty": 0,
        "skipped_cap": 0,
        "neurons_actual": 0.0,
        "neurons_reserved": 0.0,
    }
    jobs = []
    for row in lease(db, args.max_jobs, args.dry_run):
        if not eligible(row["sensitivity"]):
            continue  # belt and braces: SQL already filters
        text = chunk_input(row["text"])
        if len(text) < 200:
            stats["empty"] += 1
            continue
        reserve = est_neurons(text)
        if stats["neurons_reserved"] + reserve > args.max_neurons_per_run:
            stats["skipped_cap"] += 1
            break
        stats["neurons_reserved"] += reserve
        stats["leased"] += 1
        jobs.append((row, text))
    if args.dry_run:
        stats["done"] = stats["leased"]
        return stats

    def work(job):
        row, text = job
        summary, neurons = cf_summarize(text)
        return row, summary, neurons

    with ThreadPoolExecutor(max_workers=args.parallel) as pool:
        futures = {pool.submit(work, job): job for job in jobs}
        for fut in as_completed(futures):
            try:
                row, summary, neurons = fut.result()
            except Exception as exc:  # provider/transport/validation
                stats["failed"] += 1
                print(
                    json.dumps(
                        {"failed": type(exc).__name__, "detail": str(exc)[:200]}
                    ),
                    file=sys.stderr,
                )
                continue
            db.execute(
                """INSERT OR IGNORE INTO enrichment_records
                   (record_id, content_hash, task, task_version, schema_hash,
                    result_json, sensitivity, model_id, confidence, created_at)
                   VALUES (?,?,?,?,?,?,?,?,?,?)""",
                [
                    job_id(row["content_hash"]),
                    row["content_hash"],
                    TASK,
                    TASK_VERSION,
                    SCHEMA_HASH,
                    json.dumps(
                        {
                            "summary": summary,
                            "neurons": neurons,
                            "prompt_version": PROMPT_VERSION,
                        }
                    ),
                    row["sensitivity"],
                    MODEL_ID,
                    None,
                    datetime.now(timezone.utc).isoformat(),
                ],
            )
            stats["done"] += 1
            stats["neurons_actual"] += neurons
    return stats


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["census", "run"])
    p.add_argument("--db", default=DEFAULT_DB)
    p.add_argument(
        "--mode",
        choices=["session", "chunk"],
        default="session",
        help="session (scheduled loop) or legacy chunk mode",
    )
    p.add_argument("--max-jobs", type=int, default=150)
    p.add_argument(
        "--max-neurons-per-run",
        type=float,
        default=MAX_NEURONS_PER_RUN_DEFAULT,
        help="reserved-neuron cap (625/run x 4 = 2,500/day); leasing stops beyond it",
    )
    p.add_argument("--parallel", type=int, default=8)
    p.add_argument(
        "--dry-run",
        action="store_true",
        help="lease + estimate only; no provider calls/writes",
    )
    args = p.parse_args(argv)
    if not os.environ.get("ATLAS_TURSO_TOKEN"):
        print("ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2
    if args.command == "run" and not args.dry_run:
        if not os.environ.get("CLOUDFLARE_API_TOKEN") or not os.environ.get(
            "CLOUDFLARE_ACCOUNT_ID"
        ):
            print(
                "CLOUDFLARE_API_TOKEN / CLOUDFLARE_ACCOUNT_ID not set", file=sys.stderr
            )
            return 2
    started = int(time.time())
    if args.command == "census":
        db = Turso(shard_host(args.db), os.environ["ATLAS_TURSO_TOKEN"])
        print(json.dumps({"db": args.db, **census(db)}))
        return 0
    stats = run(args)
    stats["dry_run"] = args.dry_run
    stats["neurons_actual"] = round(stats["neurons_actual"], 3)
    stats["neurons_reserved"] = round(stats["neurons_reserved"], 3)
    print(
        json.dumps(
            {
                "run_id": f"summaries-{started}",
                "dry_run": args.dry_run,
                "model": MODEL_ID,
                "prompt_version": (
                    SESSION_PROMPT_VERSION if args.mode == "session" else PROMPT_VERSION
                ),
                **stats,
            }
        )
    )
    return exit_code(stats)


def exit_code(stats: dict) -> int:
    """Partial failure is not a failed run (cycle 4, run 53300451575:
    59/60 done, 1 unusable summary exited 1 and skipped the census /
    audit read-back). The failed count is reported in stats and the
    record stays unleased-stamped, so the next run retries it. Only
    a run that leased work and completed none of it fails."""
    if (
        stats.get("leased", 0) > 0
        and stats.get("done", 0) == 0
        and not stats.get("dry_run")
    ):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
