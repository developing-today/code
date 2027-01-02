#!/usr/bin/env python3
"""Atlas after-the-fact enrichment loop (#37138).

Hosted, bounded, idempotent. Reads eligible chunks from Turso scan
shards, classifies them with Workers AI Clef-flash (typed questions,
closed vocabularies), and writes stamped enrichment records back into
the same shard (tier-split by construction: derived data never leaves
the shard its source lives in).

Sensitivity routing is the hard rule: only `shareable` / `personal`
chunks are ever sent to a hosted model. `local-only`,
`secret-bearing`, unknown/NULL and `excluded_personal_life` chunks are
never leased to a hosted job; the SQL filter enforces it per chunk,
not per database. A model may flag a sensitivity raise; it can never
lower sensitivity and never proposes `shareable`.

Spend caps are hard: free-allocation-only by default
(--max-neurons-per-run, --max-usd-per-run 0). Cap exhaustion stops the
run cleanly; the next scheduled run resumes because records are keyed
by content_hash and already-enriched chunks are anti-joined out.

Secrets arrive by environment only, fetched per run over Actions OIDC
from the Secrets Door (names: turso.atlas-core-internal-content-token,
cloudflare.api-token-web-search). Values are never logged; output is
counts only.

Target store (lane-8 audit, 2027-01-02): the canonical internal
content store, not the fleet-repos scan shards. The originally merged
shard list could never run: turso.atlas-rw-token 404s on those shards
(per-shard tokens would be needed for all 28 internal shards) and
cloudflare.api-token-ai-inference is revoked. The content store holds
every eligible chunk (533,758 personal at audit), its token is already
granted to the summaries lane, and stamps land beside summary stamps
in the same enrichment_records table. Neuron budget: this lane is
allocated 1,000 neurons/run x 4 runs/day = 4,000/day of the 10,000/day
Workers AI free allocation (summaries 4,000/day, 2,000/day reserve
for search reranking, manual runs, and embeddings bursts); see
doc/fleet-schedule-registry.md.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone

TASK = "clef_classify"
TASK_VERSION = 1
MODEL_ID = "@cf/cloudflare/clef-flash"
# Clef-flash list price $0.038 / 1M input tokens ~= 3,455 neurons / 1M.
NEURONS_PER_MTOK = 3455
USD_PER_MTOK = 0.038
ELIGIBLE = ("shareable", "personal")
DEFAULT_SHARDS = ["atlas-core-internal-content"]
TOPICS = [
    "fleet-repos", "work-engineering", "agent-tooling", "finances",
    "infra-nix", "models-and-plans", "content", "security",
    "cloudflare", "health", "personal-admin", "home-lab",
    "people-pets", "media", "misc",
]
QUESTIONS = {
    "kind": {
        "type": "choice",
        "instructions": "What kind of content is this chunk?",
        "criteria": {
            "agent-run": "Agent session transcript or tool output",
            "code": "Source code or config",
            "prose": "Human-written prose, docs, or notes",
            "data": "Structured data, logs, or tables",
        },
    },
    "topic": {
        "type": "choice",
        "instructions": "Which single topic best fits this chunk?",
        "criteria": {t: t.replace("-", " ") for t in TOPICS},
    },
    "boilerplate": {
        "type": "score",
        "instructions": "How much of this chunk is boilerplate or repetition?",
        "criteria": ["none", "some", "mostly", "all boilerplate"],
    },
    "contains_secret_like": {
        "type": "noul",
        "instructions": "Does this chunk contain a credential, token, key, or password value?",
    },
    "personal_life": {
        "type": "noul",
        "instructions": "Is this chunk about the owner's personal life, health, family, or pets?",
    },
    "sensitivity_raise": {
        "type": "noul",
        "instructions": "Should this chunk's sensitivity be raised above its current tier?",
    },
}
SCHEMA_HASH = hashlib.sha256(
    json.dumps(QUESTIONS, sort_keys=True).encode()
).hexdigest()[:16]

DDL = [
    """CREATE TABLE IF NOT EXISTS enrichment_records (
      record_id TEXT PRIMARY KEY,
      content_hash TEXT NOT NULL,
      task TEXT NOT NULL,
      task_version INTEGER NOT NULL,
      schema_hash TEXT NOT NULL,
      result_json TEXT NOT NULL,
      sensitivity TEXT NOT NULL,
      model_id TEXT NOT NULL,
      confidence REAL,
      created_at TEXT NOT NULL,
      UNIQUE(content_hash, task, task_version, schema_hash))""",
    """CREATE TABLE IF NOT EXISTS enrichment_ledger (
      run_id TEXT NOT NULL,
      content_hash TEXT NOT NULL,
      provider TEXT NOT NULL,
      model_id TEXT NOT NULL,
      est_neurons INTEGER NOT NULL,
      est_usd REAL NOT NULL,
      outcome TEXT NOT NULL,
      created_at TEXT NOT NULL)""",
]


def job_id(content_hash: str) -> str:
    raw = f"{content_hash}|{TASK}|{TASK_VERSION}|{MODEL_ID}|{SCHEMA_HASH}"
    return hashlib.sha256(raw.encode()).hexdigest()


def est_tokens(text: str) -> int:
    # Rough planning estimate; the cap is a guardrail, not a meter.
    return max(1, len(text) // 4) + 400  # + question schema overhead


def est_neurons(tokens: int) -> int:
    return max(1, round(tokens * NEURONS_PER_MTOK / 1_000_000))


def eligible(sensitivity: str | None) -> bool:
    return sensitivity in ELIGIBLE


class Turso:
    """Minimal Hrana-over-HTTPS pipeline client for one shard DB."""

    def __init__(self, host: str, token: str):
        self.url = f"https://{host}/v2/pipeline"
        self.token = token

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
        with urllib.request.urlopen(req, timeout=60) as resp:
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

    @staticmethod
    def _arg(value):
        if value is None:
            return {"type": "null"}
        if isinstance(value, int):
            return {"type": "integer", "value": str(value)}
        if isinstance(value, float):
            return {"type": "float", "value": value}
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


def clef_classify(account_id: str, token: str, text: str) -> dict:
    body = json.dumps(
        {"model": "clef-flash", "state": text[:24000], "questions": QUESTIONS}
    ).encode()
    req = urllib.request.Request(
        f"https://api.cloudflare.com/client/v4/accounts/{account_id}"
        f"/ai/run/{MODEL_ID}",
        data=body,
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        },
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        payload = json.loads(resp.read())
    if not payload.get("success"):
        raise RuntimeError(f"workers ai error: {payload.get('errors')}")
    return payload["result"]


def shard_host(name: str) -> str:
    return f"{name}-dezren39.aws-us-east-1.turso.io"


def census(db: Turso) -> dict:
    rows = db.execute(
        "SELECT sensitivity, COUNT(*) AS n FROM chunks GROUP BY sensitivity"
    )
    out = {str(r["sensitivity"]): r["n"] for r in rows}
    out["eligible"] = sum(n for s, n in out.items() if s in ELIGIBLE)
    try:
        rec = db.execute(
            "SELECT COUNT(DISTINCT e.content_hash) AS n "
            "FROM enrichment_records e "
            "JOIN chunks c ON c.content_hash = e.content_hash "
            "WHERE e.task = ? AND c.sensitivity IN ('shareable','personal')",
            [TASK],
        )
        out["enriched"] = rec[0]["n"]
        viol = db.execute(
            "SELECT COUNT(*) AS n FROM enrichment_records "
            "WHERE task = ? AND sensitivity NOT IN ('shareable','personal')",
            [TASK],
        )
        out["violations"] = viol[0]["n"]
    except RuntimeError:
        out["enriched"] = 0
        out["violations"] = 0
    out["remaining_eligible"] = out["eligible"] - out["enriched"]
    out["coverage_pct"] = (
        round(100.0 * out["enriched"] / out["eligible"], 4)
        if out["eligible"] else 100.0
    )
    return out


def run_shard(db: Turso, args, run_id: str, budget: dict, limit: int) -> dict:
    stats = {"leased": 0, "done": 0, "failed": 0, "skipped_cap": 0}
    if not args.dry_run:
        for ddl in DDL:
            db.execute(ddl)
    rows = db.execute(
        """SELECT c.content_hash, c.text, c.sensitivity FROM chunks c
           WHERE c.sensitivity IN ('shareable','personal')
             AND NOT EXISTS (
               SELECT 1 FROM enrichment_records e
               WHERE e.content_hash = c.content_hash
                 AND e.task = ? AND e.task_version = ?
                 AND e.schema_hash = ?)
           ORDER BY c.id DESC LIMIT ?""",
        [TASK, TASK_VERSION, SCHEMA_HASH, limit],
    ) if not args.dry_run else db.execute(
        """SELECT content_hash, text, sensitivity FROM chunks
           WHERE sensitivity IN ('shareable','personal')
           ORDER BY id DESC LIMIT ?""",
        [limit],
    )
    for row in rows:
        if not eligible(row["sensitivity"]):
            continue  # belt and braces: SQL already filters
        tokens = est_tokens(row["text"] or "")
        neurons = est_neurons(tokens)
        usd = tokens * USD_PER_MTOK / 1_000_000
        if budget["neurons"] + neurons > args.max_neurons_per_run or (
            args.max_usd_per_run > 0
            and budget["usd"] + usd > args.max_usd_per_run + 1e-9
        ):
            stats["skipped_cap"] += 1
            break
        stats["leased"] += 1
        budget["neurons"] += neurons
        budget["usd"] += usd
        if args.dry_run:
            stats["done"] += 1
            continue
        now = datetime.now(timezone.utc).isoformat()
        try:
            result = clef_classify(
                args.account_id, os.environ["CF_AI_TOKEN"], row["text"] or ""
            )
            answers = result.get("answers", result)
            confidence = None
            topic = answers.get("topic") if isinstance(answers, dict) else None
            if isinstance(topic, dict):
                confidence = topic.get("confidence")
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
                    json.dumps(answers),
                    row["sensitivity"],
                    MODEL_ID,
                    confidence,
                    now,
                ],
            )
            outcome = "done"
            stats["done"] += 1
        except Exception as exc:  # provider/transport: record, stop on 429
            outcome = f"failed:{type(exc).__name__}"
            stats["failed"] += 1
            if isinstance(exc, urllib.error.HTTPError) and exc.code == 429:
                db.execute(
                    """INSERT INTO enrichment_ledger VALUES (?,?,?,?,?,?,?,?)""",
                    [run_id, row["content_hash"], "workers-ai", MODEL_ID,
                     neurons, usd, outcome, now],
                )
                break
        db.execute(
            """INSERT INTO enrichment_ledger VALUES (?,?,?,?,?,?,?,?)""",
            [run_id, row["content_hash"], "workers-ai", MODEL_ID,
             neurons, usd, outcome, now],
        )
    return stats


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["census", "run"])
    p.add_argument("--shards", default=",".join(DEFAULT_SHARDS))
    p.add_argument("--max-jobs", type=int, default=200)
    p.add_argument("--max-neurons-per-run", type=int, default=1000,
                   help="lane allocation: 1000/run x 4/day = 4000/day")
    p.add_argument("--max-usd-per-run", type=float, default=0.0,
                   help="0 = free-allocation-only (neuron cap binds)")
    p.add_argument("--account-id",
                   default=os.environ.get("CLOUDFLARE_ACCOUNT_ID", ""))
    p.add_argument("--dry-run", action="store_true")
    args = p.parse_args(argv)

    token = os.environ.get("ATLAS_TURSO_TOKEN", "")
    if not token:
        print("ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2
    if args.command == "run" and not args.dry_run:
        if not os.environ.get("CF_AI_TOKEN") or not args.account_id:
            print("CF_AI_TOKEN / CLOUDFLARE_ACCOUNT_ID not set", file=sys.stderr)
            return 2

    run_id = f"enrich-{int(time.time())}"
    budget = {"neurons": 0, "usd": 0.0}
    total = {"leased": 0, "done": 0, "failed": 0, "skipped_cap": 0}
    for name in [s.strip() for s in args.shards.split(",") if s.strip()]:
        db = Turso(shard_host(name), token)
        if args.command == "census":
            print(json.dumps({"shard": name, **census(db)}))
        else:
            remaining = args.max_jobs - total["leased"]
            if remaining <= 0:
                break
            stats = run_shard(db, args, run_id, budget, remaining)
            print(json.dumps({"shard": name, **stats}))
            for k in total:
                total[k] += stats[k]
            if stats["skipped_cap"]:
                break
    if args.command == "run":
        print(json.dumps({
            "run_id": run_id, "dry_run": args.dry_run, **total,
            "est_neurons": budget["neurons"],
            "est_usd_list": round(budget["usd"], 6),
        }))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
