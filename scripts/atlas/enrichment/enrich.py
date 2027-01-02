#!/usr/bin/env python3
"""Atlas classification enrichment loop (#37138, classify scheduling lane).

Hosted, bounded, idempotent. Reads eligible chunks from Turso scan
shards, classifies kind / topic / sensitivity with Workers AI
Clef-flash (typed questions, closed vocabularies), and writes stamped
enrichment records back into the same shard (derived data never leaves
the shard its source lives in).

Sensitivity routing is the hard rule. Canonical tiers are
public < internal < private < sensitive (legacy spellings shareable /
personal / local-only / secret-bearing map onto them during the label
migration). Only public/internal (legacy shareable/personal) chunks are
ever sent to a hosted model; private/sensitive, unknown/NULL and
excluded_personal_life chunks are never leased, enforced in SQL per
chunk and re-checked in Python. A model may propose a sensitivity
raise; it can never lower sensitivity. Raises and low-confidence
classifications are stamped (so the loop never re-spends on them) and
queued in `enrichment_review_queue` for a human.

Confidence thresholds: kind/topic/sensitivity answers below
--min-confidence (or with no confidence reported) go to the review
queue with named reasons; contains_secret_like / sensitivity_raise
probabilities at or above --raise-threshold queue a raise review.

Spend caps are hard: free-allocation-only by default
(--max-neurons-per-run, --max-usd-per-run 0). Cap exhaustion stops the
run cleanly; the next scheduled run resumes because records are keyed
by content_hash and already-classified chunks are anti-joined out.

Transport: direct Clef-flash by default (the $0 route: free Neurons,
no paid fallback exists on this path). `--via router-batch` submits
the leased batch to the AI router's POST /batch/submit and retrieves
via GET /batch/:id (items are /decision payloads); it is opt-in only
because the router pool can fall through to paid legs and has no
per-request free-only pin yet, so the hosted schedule does not use it.

Secrets arrive by environment only, fetched per run over Actions OIDC
from the Secrets Door (names: turso.<shard>-token per shard,
cloudflare.api-token-web-search). ATLAS_TURSO_TOKENS_JSON maps shard
name to token; ATLAS_TURSO_TOKEN is the single-token fallback.
AI_ROUTER_URL / AI_ROUTER_TOKEN serve router-batch mode only.
Values are never logged; output is counts only.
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
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime, timezone

TASK = "clef_classify"
TASK_VERSION = 2
MODEL_ID = "@cf/cloudflare/clef-flash"
# Ingestion caps chunks at 6,000 chars (publish.py MAX_CHUNK_CHARS);
# sending 24,000 to Clef only ever billed legacy oversized chunks.
# Head+tail keeps both ends for the sensitivity questions.
MAX_STATE_CHARS = 6000
# Clef-flash list price $0.038 / 1M input tokens ~= 3,455 neurons / 1M.
NEURONS_PER_MTOK = 3455
USD_PER_MTOK = 0.038
# Canonical tiers public < internal < private < sensitive; legacy
# spellings accepted until the label migration finishes. Only the two
# lowest tiers may leave for a hosted model.
TIER_RANK = {"public": 0, "internal": 1, "private": 2, "sensitive": 3}
LEGACY_TIER = {
    "shareable": "public",
    "personal": "internal",
    "local-only": "private",
    "secret-bearing": "sensitive",
}
ELIGIBLE = ("public", "internal", "shareable", "personal")
DEFAULT_SHARDS = [
    "atlas-core-internal-fleet-repos-01",
    "atlas-core-internal-fleet-repos-02",
    "atlas-core-internal-fleet-repos-03",
]
TOPICS = [
    "fleet-repos",
    "work-engineering",
    "agent-tooling",
    "finances",
    "infra-nix",
    "models-and-plans",
    "content",
    "security",
    "cloudflare",
    "health",
    "personal-admin",
    "home-lab",
    "people-pets",
    "media",
    "misc",
]
KINDS = ["agent-run", "code", "prose", "data"]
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
    "sensitivity": {
        "type": "choice",
        "instructions": (
            "What is the minimum sensitivity tier this chunk needs? "
            "public = safe to publish; internal = ordinary work/personal "
            "material; private = personal-life, health, financial or "
            "otherwise non-shareable detail; sensitive = credentials, "
            "keys, tokens or secret values."
        ),
        "criteria": {
            "public": "Safe to publish",
            "internal": "Ordinary work or personal material",
            "private": "Non-shareable personal/financial/health detail",
            "sensitive": "Credential, key, token or secret value",
        },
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
ELIGIBLE_SQL = ",".join(f"'{t}'" for t in ELIGIBLE)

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
    # Human-review queue: one row per stamped record needing a person
    # (low/missing confidence, proposed sensitivity raise, secret-like).
    # PK = record_id, so re-stamps never duplicate a queue entry.
    """CREATE TABLE IF NOT EXISTS enrichment_review_queue (
      record_id TEXT PRIMARY KEY,
      content_hash TEXT NOT NULL,
      task TEXT NOT NULL,
      reasons_json TEXT NOT NULL,
      confidences_json TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'pending',
      created_at TEXT NOT NULL)""",
]


def job_id(content_hash: str) -> str:
    raw = f"{content_hash}|{TASK}|{TASK_VERSION}|{MODEL_ID}|{SCHEMA_HASH}"
    return hashlib.sha256(raw.encode()).hexdigest()


def state_text(text: str | None) -> str:
    """Bounded Clef state: whole chunk if it fits, else head+tail."""
    t = text or ""
    if len(t) <= MAX_STATE_CHARS:
        return t
    head = MAX_STATE_CHARS * 2 // 3
    tail = MAX_STATE_CHARS - head - len("\n[...]\n")
    return t[:head] + "\n[...]\n" + t[-tail:]


def est_tokens(text: str) -> int:
    # Rough planning estimate; the cap is a guardrail, not a meter.
    return max(1, min(len(text), MAX_STATE_CHARS) // 4) + 400  # + schema


def est_neurons(tokens: int) -> int:
    return max(1, round(tokens * NEURONS_PER_MTOK / 1_000_000))


def canonical_tier(sensitivity: str | None) -> str | None:
    if sensitivity in TIER_RANK:
        return sensitivity
    return LEGACY_TIER.get(sensitivity or "")


def eligible(sensitivity: str | None) -> bool:
    return sensitivity in ELIGIBLE


def _num(value) -> float | None:
    if isinstance(value, bool):
        return 1.0 if value else 0.0
    if isinstance(value, (int, float)):
        return float(value)
    return None


def parse_answer(answer) -> tuple[str | None, float | None]:
    """(label, confidence) from a choice/noul answer of unknown shape.

    Accepts "code", 0.7, {choice|value|label|answer: ..., confidence|
    probability|score: ...}, and {probabilities: {label: p, ...}}.
    """
    if isinstance(answer, str):
        return answer, None
    if isinstance(answer, (int, float)) and not isinstance(answer, bool):
        return None, float(answer)
    if not isinstance(answer, dict):
        return None, None
    probs = answer.get("probabilities") or answer.get("probs")
    label = None
    for key in ("choice", "value", "label", "answer", "result"):
        if isinstance(answer.get(key), str):
            label = answer[key]
            break
    conf = None
    for key in ("confidence", "probability", "score", "prob"):
        conf = _num(answer.get(key))
        if conf is not None:
            break
    if isinstance(probs, dict) and probs:
        ranked = sorted(
            ((k, _num(v)) for k, v in probs.items() if _num(v) is not None),
            key=lambda kv: -kv[1],
        )
        if ranked:
            if label is None:
                label = ranked[0][0]
            if conf is None:
                conf = dict(ranked).get(label, ranked[0][1])
    if label is None and isinstance(answer.get("answer"), bool):
        conf = _num(answer["answer"]) if conf is None else conf
    return label, conf


def assess(
    answers: dict,
    current_sensitivity: str | None,
    min_confidence: float,
    raise_threshold: float,
) -> dict:
    """Classify one answer set; name every human-review reason.

    Sensitivity is never lowered: proposed_tier is max(current,
    model-proposed). A raise, a secret-like hit, or any low/missing
    kind/topic/sensitivity confidence queues the record for review.
    """
    answers = answers if isinstance(answers, dict) else {}
    kind, kind_conf = parse_answer(answers.get("kind"))
    topic, topic_conf = parse_answer(answers.get("topic"))
    sens, sens_conf = parse_answer(answers.get("sensitivity"))
    _, secret_p = parse_answer(answers.get("contains_secret_like"))
    _, raise_p = parse_answer(answers.get("sensitivity_raise"))
    if kind not in KINDS:
        kind = None
    if topic not in TOPICS:
        topic = None
    proposed = canonical_tier(sens)
    current = canonical_tier(current_sensitivity) or "internal"
    effective = current
    if proposed and TIER_RANK[proposed] > TIER_RANK[current]:
        effective = proposed
    reasons = []
    for name, label, conf in (
        ("kind", kind, kind_conf),
        ("topic", topic, topic_conf),
        ("sensitivity", proposed, sens_conf),
    ):
        if label is None:
            reasons.append(f"missing-{name}")
        elif conf is None:
            reasons.append(f"no-confidence-{name}")
        elif conf < min_confidence:
            reasons.append(f"low-confidence-{name}")
    if effective != current:
        reasons.append(f"sensitivity-raise:{current}->{effective}")
    if secret_p is not None and secret_p >= raise_threshold:
        reasons.append("secret-like")
    if raise_p is not None and raise_p >= raise_threshold and effective == current:
        reasons.append("sensitivity-raise-flag")
    confidences = {
        "kind": kind_conf,
        "topic": topic_conf,
        "sensitivity": sens_conf,
        "contains_secret_like": secret_p,
        "sensitivity_raise": raise_p,
    }
    known = [c for c in (kind_conf, topic_conf, sens_conf) if c is not None]
    return {
        "kind": kind,
        "topic": topic,
        "sensitivity_proposed": proposed,
        "sensitivity_effective": effective,
        "confidences": confidences,
        "confidence": min(known) if known else None,
        "review_reasons": reasons,
    }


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


def _post_json(
    url: str,
    token: str,
    payload: dict,
    timeout: int = 60,
    opener=urllib.request.urlopen,
) -> dict:
    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode(),
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        },
    )
    with opener(req, timeout=timeout) as resp:
        return json.loads(resp.read())


def clef_classify(account_id: str, token: str, text: str) -> dict:
    payload = _post_json(
        f"https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/run/{MODEL_ID}",
        token,
        {"model": "clef-flash", "state": state_text(text), "questions": QUESTIONS},
    )
    if not payload.get("success"):
        raise RuntimeError(f"workers ai error: {payload.get('errors')}")
    return payload["result"]


def router_batch_classify(
    base_url: str,
    token: str,
    rows: list[dict],
    wait_seconds: int = 600,
    opener=urllib.request.urlopen,
    sleep=time.sleep,
) -> dict[str, dict]:
    """Submit leased rows to the AI router batch API; retrieve answers.

    Items are /decision payloads keyed by job_id. Returns
    {content_hash: answers}; per-item errors come back as
    {"error": ...} so one bad item never loses the batch.
    """
    base = base_url.rstrip("/")
    items = [
        {
            "id": job_id(r["content_hash"]),
            "kind": "decision",
            "payload": {"state": state_text(r["text"]), "questions": QUESTIONS},
        }
        for r in rows
    ]
    submitted = _post_json(
        f"{base}/batch/submit", token, {"items": items}, opener=opener
    )
    batch_id = submitted.get("job_id") or submitted.get("id")
    if not batch_id:
        raise RuntimeError("router batch submit returned no job_id")
    deadline = time.time() + wait_seconds
    while True:
        req = urllib.request.Request(
            f"{base}/batch/{batch_id}",
            headers={"Authorization": f"Bearer {token}"},
        )
        with opener(req, timeout=60) as resp:
            job = json.loads(resp.read())
        if job.get("state") in ("done", "failed"):
            break
        if time.time() >= deadline:
            raise RuntimeError(
                f"router batch {batch_id} not done in "
                f"{wait_seconds}s (state={job.get('state')})"
            )
        sleep(5)
    results = job.get("results") or {}
    by_hash = {}
    for row in rows:
        result = results.get(job_id(row["content_hash"]))
        if not isinstance(result, dict):
            by_hash[row["content_hash"]] = {"error": "missing-result"}
        elif "error" in result:
            by_hash[row["content_hash"]] = {"error": str(result["error"])}
        else:
            by_hash[row["content_hash"]] = result.get("answers", result)
    return by_hash


def shard_host(name: str) -> str:
    return f"{name}-dezren39.aws-us-east-1.turso.io"


def shard_token(name: str) -> str:
    raw = os.environ.get("ATLAS_TURSO_TOKENS_JSON", "")
    if raw:
        try:
            mapping = json.loads(raw)
        except json.JSONDecodeError:
            mapping = {}
        if isinstance(mapping, dict) and mapping.get(name):
            return str(mapping[name])
    return os.environ.get("ATLAS_TURSO_TOKEN", "")


def remaining(db: Turso) -> int:
    rows = db.execute(
        f"""SELECT COUNT(*) AS n FROM chunks c
            WHERE c.sensitivity IN ({ELIGIBLE_SQL})
              AND NOT EXISTS (
                SELECT 1 FROM enrichment_records e
                WHERE e.content_hash = c.content_hash
                  AND e.task = ? AND e.task_version = ?
                  AND e.schema_hash = ?)""",
        [TASK, TASK_VERSION, SCHEMA_HASH],
    )
    return rows[0]["n"]


def census(db: Turso) -> dict:
    rows = db.execute(
        "SELECT sensitivity, COUNT(*) AS n FROM chunks GROUP BY sensitivity"
    )
    out = {str(r["sensitivity"]): r["n"] for r in rows}
    for key, sql, args in (
        (
            "enriched",
            "SELECT COUNT(*) AS n FROM enrichment_records WHERE task = ?",
            [TASK],
        ),
        (
            "review_pending",
            "SELECT COUNT(*) AS n FROM enrichment_review_queue "
            "WHERE task = ? AND status = 'pending'",
            [TASK],
        ),
    ):
        try:
            out[key] = db.execute(sql, args)[0]["n"]
        except RuntimeError:
            out[key] = 0
    try:
        out["remaining_eligible"] = remaining(db)
    except RuntimeError:
        out["remaining_eligible"] = None
    return out


def _stamp(db: Turso, row: dict, answers: dict, verdict: dict, now: str) -> None:
    record_id = job_id(row["content_hash"])
    db.execute(
        """INSERT OR IGNORE INTO enrichment_records
           (record_id, content_hash, task, task_version, schema_hash,
            result_json, sensitivity, model_id, confidence, created_at)
           VALUES (?,?,?,?,?,?,?,?,?,?)""",
        [
            record_id,
            row["content_hash"],
            TASK,
            TASK_VERSION,
            SCHEMA_HASH,
            json.dumps({"answers": answers, "assessment": verdict}),
            row["sensitivity"],
            MODEL_ID,
            verdict["confidence"],
            now,
        ],
    )
    if verdict["review_reasons"]:
        db.execute(
            """INSERT OR IGNORE INTO enrichment_review_queue
               (record_id, content_hash, task, reasons_json,
                confidences_json, status, created_at)
               VALUES (?,?,?,?,?,'pending',?)""",
            [
                record_id,
                row["content_hash"],
                TASK,
                json.dumps(verdict["review_reasons"]),
                json.dumps(verdict["confidences"]),
                now,
            ],
        )


def run_shard(db: Turso, args, run_id: str, budget: dict) -> dict:
    stats = {
        "scanned": 0,
        "classified": 0,
        "failed": 0,
        "skipped_cap": 0,
        "low_confidence_queued": 0,
        "remaining": None,
        "by_kind": Counter(),
        "by_topic": Counter(),
        "by_sensitivity": Counter(),
        "by_review_reason": Counter(),
        "_conf_sum": Counter(),
        "_conf_n": Counter(),
    }
    if not args.dry_run:
        for ddl in DDL:
            db.execute(ddl)
    anti_join = (
        ""
        if args.dry_run
        else """
             AND NOT EXISTS (
               SELECT 1 FROM enrichment_records e
               WHERE e.content_hash = c.content_hash
                 AND e.task = ? AND e.task_version = ?
                 AND e.schema_hash = ?)"""
    )
    params = (
        [args.max_jobs]
        if args.dry_run
        else [TASK, TASK_VERSION, SCHEMA_HASH, args.max_jobs]
    )
    rows = db.execute(
        f"""SELECT c.content_hash, c.text, c.sensitivity FROM chunks c
            WHERE c.sensitivity IN ({ELIGIBLE_SQL}){anti_join}
            ORDER BY c.id DESC LIMIT ?""",
        params,
    )
    leased = []
    for row in rows:
        if not eligible(row["sensitivity"]):
            continue  # belt and braces: SQL already filters
        stats["scanned"] += 1
        tokens = est_tokens(row["text"] or "")
        neurons = est_neurons(tokens)
        usd = tokens * USD_PER_MTOK / 1_000_000
        over_neurons = budget["neurons"] + neurons > args.max_neurons_per_run
        over_usd = (
            args.max_usd_per_run > 0
            and budget["usd"] + usd > args.max_usd_per_run + 1e-9
        )
        if over_neurons or over_usd:
            stats["skipped_cap"] += 1
            break
        budget["neurons"] += neurons
        budget["usd"] += usd
        leased.append((row, neurons, usd))
    if args.dry_run:
        stats["classified"] = len(leased)
        return _finish(db, stats, dry_run=True)

    answers_by_hash: dict[str, dict] = {}
    provider = "workers-ai"
    if args.via == "router-batch" and leased:
        provider = "ai-router-batch"
        try:
            answers_by_hash = router_batch_classify(
                os.environ["AI_ROUTER_URL"],
                os.environ["AI_ROUTER_TOKEN"],
                [r for r, _, _ in leased],
                wait_seconds=args.batch_wait_seconds,
            )
        except Exception as exc:
            answers_by_hash = {
                r["content_hash"]: {"error": type(exc).__name__} for r, _, _ in leased
            }
    if args.via == "direct" and leased:
        # Classify in parallel (provider-bound); all shard writes stay
        # serial below so Turso never sees concurrent stamp writers.
        def _one(item):
            row = item[0]
            result = clef_classify(
                args.account_id, os.environ["CF_AI_TOKEN"], row["text"] or ""
            )
            return row["content_hash"], result.get("answers", result)

        with ThreadPoolExecutor(max_workers=max(1, args.parallel)) as pool:
            futures = {pool.submit(_one, item): item for item in leased}
            for fut in as_completed(futures):
                row = futures[fut][0]
                try:
                    answers_by_hash[row["content_hash"]] = fut.result()[1]
                except Exception as exc:
                    answers_by_hash[row["content_hash"]] = {"error": exc}
    stop = False
    for row, neurons, usd in leased:
        if stop:
            break
        now = datetime.now(timezone.utc).isoformat()
        try:
            answers = answers_by_hash.get(row["content_hash"], {})
            if "error" in answers:
                err = answers["error"]
                if isinstance(err, Exception):
                    raise err
                raise RuntimeError(f"classify: {err}")
            verdict = assess(
                answers, row["sensitivity"], args.min_confidence, args.raise_threshold
            )
            _stamp(db, row, answers, verdict, now)
            stats["classified"] += 1
            stats["by_kind"][verdict["kind"] or "unknown"] += 1
            stats["by_topic"][verdict["topic"] or "unknown"] += 1
            stats["by_sensitivity"][verdict["sensitivity_effective"]] += 1
            if verdict["review_reasons"]:
                stats["low_confidence_queued"] += 1
                stats["by_review_reason"].update(
                    r.split(":")[0] for r in verdict["review_reasons"]
                )
            for field, conf in verdict["confidences"].items():
                if conf is not None:
                    stats["_conf_sum"][field] += conf
                    stats["_conf_n"][field] += 1
            outcome = "done" if not verdict["review_reasons"] else "done:review-queued"
        except Exception as exc:  # provider/transport: record, stop on 429
            outcome = f"failed:{type(exc).__name__}"
            stats["failed"] += 1
            db.execute(
                "INSERT INTO enrichment_ledger VALUES (?,?,?,?,?,?,?,?)",
                [
                    run_id,
                    row["content_hash"],
                    provider,
                    MODEL_ID,
                    neurons,
                    usd,
                    outcome,
                    now,
                ],
            )
            if isinstance(exc, urllib.error.HTTPError) and exc.code == 429:
                stop = True
            continue
        db.execute(
            "INSERT INTO enrichment_ledger VALUES (?,?,?,?,?,?,?,?)",
            [
                run_id,
                row["content_hash"],
                provider,
                MODEL_ID,
                neurons,
                usd,
                outcome,
                now,
            ],
        )
    return _finish(db, stats, dry_run=False)


def _finish(db: Turso, stats: dict, dry_run: bool) -> dict:
    if not dry_run:
        try:
            stats["remaining"] = remaining(db)
        except RuntimeError:
            stats["remaining"] = None
    for key in ("by_kind", "by_topic", "by_sensitivity", "by_review_reason"):
        stats[key] = dict(sorted(stats[key].items()))
    sums, ns = stats.pop("_conf_sum"), stats.pop("_conf_n")
    stats["confidence_means"] = {
        k: round(sums[k] / ns[k], 4) for k in sorted(ns) if ns[k]
    }
    return stats


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["census", "run"])
    p.add_argument("--shards", default=",".join(DEFAULT_SHARDS))
    p.add_argument("--max-jobs", type=int, default=200)
    p.add_argument(
        "--max-neurons-per-run",
        type=int,
        default=41,
        help="classification slice: 1,000/day over 24 hourly runs (#37138)",
    )
    p.add_argument(
        "--max-usd-per-run",
        type=float,
        default=0.0,
        help="0 = free-allocation-only (neuron cap binds)",
    )
    p.add_argument(
        "--min-confidence",
        type=float,
        default=0.30,
        help="kind/topic/sensitivity below this queue for review",
    )
    p.add_argument(
        "--raise-threshold",
        type=float,
        default=0.5,
        help="secret-like/raise probability at/above this queues",
    )
    p.add_argument(
        "--via",
        choices=["direct", "router-batch"],
        default="direct",
        help="direct Clef-flash ($0) or AI router batch submit/"
        "retrieve (opt-in; pool may use paid legs)",
    )
    p.add_argument("--batch-wait-seconds", type=int, default=600)
    p.add_argument(
        "--parallel",
        type=int,
        default=12,
        help="concurrent provider calls (writes stay serial)",
    )
    p.add_argument("--account-id", default=os.environ.get("CLOUDFLARE_ACCOUNT_ID", ""))
    p.add_argument("--dry-run", action="store_true")
    args = p.parse_args(argv)
    shards = [s.strip() for s in args.shards.split(",") if s.strip()]

    if any(not shard_token(s) for s in shards):
        print(
            "per-shard Turso token missing (ATLAS_TURSO_TOKENS_JSON / "
            "ATLAS_TURSO_TOKEN)",
            file=sys.stderr,
        )
        return 2
    if args.command == "run" and not args.dry_run:
        if args.via == "direct" and (
            not os.environ.get("CF_AI_TOKEN") or not args.account_id
        ):
            print("CF_AI_TOKEN / CLOUDFLARE_ACCOUNT_ID not set", file=sys.stderr)
            return 2
        if args.via == "router-batch" and (
            not os.environ.get("AI_ROUTER_URL") or not os.environ.get("AI_ROUTER_TOKEN")
        ):
            print("AI_ROUTER_URL / AI_ROUTER_TOKEN not set", file=sys.stderr)
            return 2

    run_id = f"classify-{int(time.time())}"
    budget = {"neurons": 0, "usd": 0.0}
    # Fair-share the caps across shards: a single shared budget lets
    # the first shard consume the whole run and starve the rest
    # forever (observed live 2027-01-02).
    per_shard_neurons = max(1, -(-args.max_neurons_per_run // len(shards)))
    total = {
        "scanned": 0,
        "classified": 0,
        "failed": 0,
        "skipped_cap": 0,
        "low_confidence_queued": 0,
        "remaining": 0,
    }
    by = {
        "by_kind": Counter(),
        "by_topic": Counter(),
        "by_sensitivity": Counter(),
        "by_review_reason": Counter(),
    }
    for name in shards:
        db = Turso(shard_host(name), shard_token(name))
        if args.command == "census":
            print(json.dumps({"shard": name, **census(db)}))
            continue
        shard_args = argparse.Namespace(**vars(args))
        shard_args.max_neurons_per_run = per_shard_neurons
        shard_budget = {"neurons": 0, "usd": 0.0}
        stats = run_shard(db, shard_args, run_id, shard_budget)
        budget["neurons"] += shard_budget["neurons"]
        budget["usd"] += shard_budget["usd"]
        print(json.dumps({"shard": name, **stats}))
        for key in (
            "scanned",
            "classified",
            "failed",
            "skipped_cap",
            "low_confidence_queued",
        ):
            total[key] += stats[key]
        if stats["remaining"] is not None:
            total["remaining"] += stats["remaining"]
        for key in by:
            by[key].update(stats[key])
    if args.command == "run":
        print(
            json.dumps(
                {
                    "run_id": run_id,
                    "dry_run": args.dry_run,
                    "via": args.via,
                    **total,
                    **{k: dict(sorted(v.items())) for k, v in by.items()},
                    "est_neurons": budget["neurons"],
                    "est_usd_list": round(budget["usd"], 6),
                    "cost_usd": 0
                    if args.max_usd_per_run == 0
                    else round(budget["usd"], 6),
                }
            )
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
