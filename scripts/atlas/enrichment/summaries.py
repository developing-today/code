#!/usr/bin/env python3
"""Atlas record summaries — after-the-fact enrichment lane (#37138).

Batch-summarizes Atlas chunk records that lack a summary and writes
the result back as `task='summary'` rows in the same store's
`enrichment_records` table (the table enrich.py's classify lane
uses), stamped with model and prompt version. Idempotent: chunks
already summarized at the current prompt version are anti-joined
out, so the scheduled hosted loop resumes where the last run
stopped and new records are picked up automatically.

Why chunks, not sessions: the content store's `messages` table has
no session_id index and a CREATE INDEX attempt 502s on the hosted
DB (verified 2027-01-02), so session-text assembly rescans 644k
messages per lease. Chunks carry their text inline and lease by
primary key. Session summaries remain a follow-on once that index
exists.

Sensitivity routing matches enrich.py: only `shareable` / `personal`
(legacy) or `public` / `internal` (canonical) chunks are ever sent
to a hosted model. `local-only`/`private`, `secret-bearing`/
`sensitive`, unknown/NULL chunks are never leased; the SQL
filter enforces it per chunk.

Provider: Workers AI via the `cf` CLI only (wrangler is banned),
model @cf/ibm-granite/granite-4.0-h-micro — the cheapest credible
text-generation model in the catalog at check time (2027-01-02:
$0.017/M input, $0.112/M output tokens). No GCP spend. Spend is
capped in neurons (--max-neurons-per-run; the scheduled loop passes
1000, this lane's allocation of 4,000/day of the 10,000/day free
allocation -- classify 4,000/day, 2,000/day reserve; see
doc/fleet-schedule-registry.md); estimated neurons are reserved before
each call and actual usage.neurons from the provider response is
recorded per row. Cap exhaustion stops leasing cleanly.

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
DEFAULT_DB = "atlas-core-internal-content"
MAX_INPUT_CHARS = 3500
# Observed 2027-01-02: ~0.29 neurons for 81 tokens (~3.6 / 1k).
# Reserve at 6 neurons / 1k estimated tokens (~1.7x observed) so
# the free-allocation cap binds before billing.
NEURONS_PER_KTOK_RESERVE = 6.0

TASK = "summary"
TASK_VERSION = 1
SCHEMA_HASH = hashlib.sha256(
    f"{TASK}|{PROMPT_VERSION}|{MODEL_ID}".encode()).hexdigest()[:16]
# Same DDL as enrich.py (shared table); IF NOT EXISTS makes the two
# lanes order-independent.
from enrich import DDL  # noqa: E402

SYSTEM_PROMPT = (
    "You summarize Atlas records for a search index. Reply with only a "
    "factual 1-2 sentence summary of what the record says, was done, or "
    "was decided. No preamble, no markdown, no speculation beyond the text."
)


def chunk_input(text: str | None) -> str:
    """Bounded chunk text for the model."""
    return (text or "").strip()[:MAX_INPUT_CHARS]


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
            cleaned = cleaned[len(prefix):].lstrip(" :")
            break
    return cleaned if len(cleaned) >= 20 else None


def cf_summarize(text: str) -> tuple[str, float]:
    """One Workers AI call through the cf CLI; returns (summary, neurons)."""
    body = {
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": text},
        ],
        "max_tokens": 120,
        "temperature": 0.2,
    }
    with tempfile.NamedTemporaryFile(
        "w", suffix=".json", delete=False
    ) as fh:
        json.dump(body, fh)
        path = fh.name
    try:
        proc = subprocess.run(
            ["cf", "ai", "run", MODEL_ID, "--body", f"@{path}"],
            capture_output=True, text=True, timeout=180,
            env=os.environ.copy(),
        )
    finally:
        os.unlink(path)
    if proc.returncode != 0:
        raise RuntimeError(f"cf ai run failed rc={proc.returncode}: "
                           f"{(proc.stderr or proc.stdout)[:300]}")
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
    return out


def lease(db: Turso, limit: int, dry_run: bool) -> list[dict]:
    if dry_run:
        return db.execute(
            """SELECT content_hash, text, sensitivity FROM chunks
               WHERE sensitivity IN ('shareable','personal','public','internal')
                 AND LENGTH(text) >= 200
               ORDER BY id ASC LIMIT ?""", [limit])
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
        [TASK, TASK_VERSION, SCHEMA_HASH, limit])


def run(args) -> dict:
    db = Turso(shard_host(args.db), os.environ["ATLAS_TURSO_TOKEN"])
    if not args.dry_run:
        for ddl in DDL:
            db.execute(ddl)
    stats = {"leased": 0, "done": 0, "failed": 0, "empty": 0,
             "skipped_cap": 0, "neurons_actual": 0.0,
             "neurons_reserved": 0.0}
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
                print(json.dumps({"failed": type(exc).__name__,
                                  "detail": str(exc)[:200]}),
                      file=sys.stderr)
                continue
            db.execute(
                """INSERT OR IGNORE INTO enrichment_records
                   (record_id, content_hash, task, task_version, schema_hash,
                    result_json, sensitivity, model_id, confidence, created_at)
                   VALUES (?,?,?,?,?,?,?,?,?,?)""",
                [job_id(row["content_hash"]), row["content_hash"], TASK,
                 TASK_VERSION, SCHEMA_HASH,
                 json.dumps({"summary": summary, "neurons": neurons,
                             "prompt_version": PROMPT_VERSION}),
                 row["sensitivity"], MODEL_ID, None,
                 datetime.now(timezone.utc).isoformat()],
            )
            stats["done"] += 1
            stats["neurons_actual"] += neurons
    return stats


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["census", "run"])
    p.add_argument("--db", default=DEFAULT_DB)
    p.add_argument("--max-jobs", type=int, default=200)
    p.add_argument("--max-neurons-per-run", type=float, default=8000.0,
                   help="free-allocation cap; leasing stops beyond it")
    p.add_argument("--parallel", type=int, default=8)
    p.add_argument("--dry-run", action="store_true",
                   help="lease + estimate only; no provider calls/writes")
    args = p.parse_args(argv)
    if not os.environ.get("ATLAS_TURSO_TOKEN"):
        print("ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2
    if args.command == "run" and not args.dry_run:
        if not os.environ.get("CLOUDFLARE_API_TOKEN") or not os.environ.get(
            "CLOUDFLARE_ACCOUNT_ID"
        ):
            print("CLOUDFLARE_API_TOKEN / CLOUDFLARE_ACCOUNT_ID not set",
                  file=sys.stderr)
            return 2
    started = int(time.time())
    if args.command == "census":
        db = Turso(shard_host(args.db), os.environ["ATLAS_TURSO_TOKEN"])
        print(json.dumps({"db": args.db, **census(db)}))
        return 0
    stats = run(args)
    stats["neurons_actual"] = round(stats["neurons_actual"], 3)
    stats["neurons_reserved"] = round(stats["neurons_reserved"], 3)
    print(json.dumps({"run_id": f"summaries-{started}",
                      "dry_run": args.dry_run, "model": MODEL_ID,
                      "prompt_version": PROMPT_VERSION, **stats}))
    return 0 if stats["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
