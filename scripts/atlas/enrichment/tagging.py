#!/usr/bin/env python3
"""Atlas topic/tag enrichment loop — scheduling lane (#37138).

Batch-first, hosted, idempotent. Leases eligible chunks from the
internal content store, stamps each with a topic + up to three
taxonomy tags from a typed decision call (Workers AI Clef-flash,
$0.038/1M input tokens, inside the 10,000 Neurons/day free
allocation), and writes `task='tagging'` rows into the same store's
`enrichment_records` table, stamped with prompt version, schema
hash, intended model, and the provider/model that actually served.

Transport is batch submit/retrieve, cross-session by construction:

- `submit` leases a capped batch, persists its manifest in
  `enrichment_batches` / `enrichment_batch_items` (hashes and
  sensitivity only, never chunk text), and — when an AI-router token
  is present — posts it to the router's `/batch/submit`
  (ai:batch capability; /decision pooling behind it, Gemini
  disabled in that pool) and records the router job id.
- `retrieve` drains submitted batches in a later process/session:
  router batches are fetched from `/batch/<id>/retrieve`; direct
  batches (no router token: Workers AI Clef-flash via the `cf` CLI
  only, wrangler is banned) are computed then. Either way results
  are applied idempotently and the manifest is marked terminal.
- `run` is the hosted schedule shape: retrieve pending first
  (backpressure + crash recovery), then submit one new capped
  batch and retrieve it, then a counts-only quality spot-check
  sample of the stamps now in the store.

Sensitivity is the hard rule: only `shareable` / `personal`
(canonical `public` / `internal`) chunks are ever sent to a hosted
model. `local-only`, `secret-bearing`, `private`, `sensitive`,
unknown/NULL and every other label are refused in SQL
and re-checked in Python before any provider call, including on
retrieve (a chunk whose sensitivity was raised after submit is
refused, never sent). The secret store is never opened.

Idempotency: a stamp is keyed by (content_hash, task, task_version,
schema_hash) where schema_hash covers prompt version + questions +
intended model, so a prompt/model change re-tags under a new stamp
and reruns of the same version anti-join out. Pending batch items
also anti-join, so two sessions never lease the same chunk twice.

Caps are hard and reserved before leasing: --max-jobs,
--max-neurons-per-run (estimated with a safety factor, so the free
allocation binds before billing), --max-usd-per-run (0 = free
allocation only; the list-price estimate is still reported), and
--max-pending-batches backpressure. No GCP/Gemini anywhere.

Secrets arrive by environment only, fetched by name over Actions
OIDC in the hosted workflow (turso.atlas-core-internal-content-token,
cloudflare.api-token-web-search, cloudflare.ai-router-token-enrichment when
vaulted). Values are never logged; output is counts only.

Operator-script contract (#3352): argparse declares the whole
command line and parses strictly before any network or write step;
unknown arguments are a usage error with a non-zero exit.
"""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime, timezone

from enrich import DDL as RECORD_DDL
from enrich import TOPICS, Turso, eligible, shard_host

TASK = "tagging"
TASK_VERSION = 1
PROMPT_VERSION = "tagging-v1"
INTENDED_MODEL = "@cf/cloudflare/clef-flash"
ROUTER_MODEL = "clef-flash"
DEFAULT_DB = "atlas-core-internal-content"
DEFAULT_ROUTER_BASE = "https://ai-router.developing-today.workers.dev"
MAX_INPUT_CHARS = 3000
MIN_TEXT_CHARS = 80
# Clef-flash list price $0.038 / 1M input tokens ~= 3,455 neurons / 1M.
NEURONS_PER_MTOK = 3455
USD_PER_MTOK = 0.038
# Reserve headroom over the point estimate so caps bind before billing.
RESERVE_FACTOR = 1.25
# Measured 2027-01-02: each 41-choice tag question costs ~670 input
# tokens of schema overhead in Clef-flash, dwarfing average chunk
# text (~150 tokens). Two tag questions + derived topic is the
# cheapest shape that still stamps topic + tags (see TAG_TOPIC).
SCHEMA_OVERHEAD_TOKENS = 1400
TAG_PROBABILITY_FLOOR = 0.20
PRIMARY_TAG_FLOOR = 0.10
MAX_FAILED_ATTEMPTS = 3

# Taxonomy shared with the deterministic session tagger
# (pkgs/atlas-search/tools/atlas_tag_enrich.py) so chunk stamps and
# session stamps speak the same tag vocabulary.
TAGS = [
    "rust",
    "go",
    "python",
    "typescript",
    "nix",
    "github-ci",
    "cloudflare",
    "turso",
    "database",
    "atlas-search",
    "id-platform",
    "opencode",
    "agent-orchestration",
    "llm-models",
    "mcp",
    "android",
    "security",
    "networking",
    "home-lab",
    "laptop-hardware",
    "finances",
    "health",
    "pets",
    "family",
    "travel",
    "media",
    "writing-docs",
    "research",
    "design",
    "debugging",
    "deployment",
    "backup",
    "scheduling",
    "email-comms",
    "shopping",
    "work-engineering",
    "ai-subscriptions",
    "git-history",
    "testing",
    "performance",
]


# tag -> coarse topic, shared with the deterministic session tagger
# (atlas_tag_enrich.TAXONOMY). The topic stamp is derived from the
# primary tag: a separate topic question measured worse (2027-01-02
# probe: work-engineering for a rust/CI chunk) and costs ~670 more
# schema tokens per chunk.
TAG_TOPIC = {
    "rust": "fleet-repos",
    "go": "fleet-repos",
    "python": "fleet-repos",
    "typescript": "fleet-repos",
    "nix": "infra-nix",
    "github-ci": "fleet-repos",
    "cloudflare": "cloudflare",
    "turso": "fleet-repos",
    "database": "fleet-repos",
    "atlas-search": "fleet-repos",
    "id-platform": "fleet-repos",
    "opencode": "agent-tooling",
    "agent-orchestration": "agent-tooling",
    "llm-models": "models-and-plans",
    "mcp": "agent-tooling",
    "android": "fleet-repos",
    "security": "security",
    "networking": "home-lab",
    "home-lab": "home-lab",
    "laptop-hardware": "home-lab",
    "finances": "finances",
    "health": "health",
    "pets": "people-pets",
    "family": "people-pets",
    "travel": "misc",
    "media": "media",
    "writing-docs": "content",
    "research": "content",
    "design": "content",
    "debugging": "fleet-repos",
    "deployment": "infra-nix",
    "backup": "infra-nix",
    "scheduling": "personal-admin",
    "email-comms": "personal-admin",
    "shopping": "personal-admin",
    "work-engineering": "work-engineering",
    "ai-subscriptions": "models-and-plans",
    "git-history": "fleet-repos",
    "testing": "fleet-repos",
    "performance": "fleet-repos",
}


def _tag_question(instructions: str, allow_none: bool) -> dict:
    # Empty criteria descriptions: measured ~110 tokens/question
    # cheaper than humanized labels, same top choices on probes.
    criteria = {t: "" for t in TAGS}
    if allow_none:
        criteria["none"] = ""
    return {"type": "choice", "instructions": instructions, "criteria": criteria}


QUESTIONS = {
    "primary_tag": _tag_question("Primary tag?", allow_none=False),
    "secondary_tag": _tag_question("Second tag, or none?", allow_none=True),
}
SCHEMA_HASH = hashlib.sha256(
    json.dumps(
        {"prompt": PROMPT_VERSION, "model": INTENDED_MODEL, "questions": QUESTIONS},
        sort_keys=True,
    ).encode()
).hexdigest()[:16]

BATCH_DDL = [
    """CREATE TABLE IF NOT EXISTS enrichment_batches (
      batch_id TEXT PRIMARY KEY,
      task TEXT NOT NULL,
      prompt_version TEXT NOT NULL,
      schema_hash TEXT NOT NULL,
      intended_model TEXT NOT NULL,
      transport TEXT NOT NULL,
      router_job_id TEXT,
      state TEXT NOT NULL,
      item_count INTEGER NOT NULL,
      est_neurons REAL NOT NULL,
      est_usd_list REAL NOT NULL,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      error TEXT)""",
    """CREATE TABLE IF NOT EXISTS enrichment_batch_items (
      batch_id TEXT NOT NULL,
      content_hash TEXT NOT NULL,
      task TEXT NOT NULL,
      schema_hash TEXT NOT NULL,
      sensitivity TEXT NOT NULL,
      est_neurons REAL NOT NULL,
      state TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      PRIMARY KEY (batch_id, content_hash))""",
    """CREATE UNIQUE INDEX IF NOT EXISTS enrichment_batch_items_live
       ON enrichment_batch_items(content_hash, task, schema_hash)
       WHERE state IN ('pending', 'applied')""",
]


def job_id(content_hash: str) -> str:
    raw = (
        f"{content_hash}|{TASK}|{TASK_VERSION}|{PROMPT_VERSION}|"
        f"{INTENDED_MODEL}|{SCHEMA_HASH}"
    )
    return hashlib.sha256(raw.encode()).hexdigest()


def est_tokens(text: str) -> int:
    return max(1, len(text) // 4) + SCHEMA_OVERHEAD_TOKENS


def est_neurons(text: str) -> float:
    return est_tokens(text) * NEURONS_PER_MTOK / 1_000_000 * RESERVE_FACTOR


def est_usd_list(text: str) -> float:
    return est_tokens(text) * USD_PER_MTOK / 1_000_000


def chunk_input(text: str | None) -> str:
    return (text or "").strip()[:MAX_INPUT_CHARS]


def select_within_caps(
    rows: list[dict], max_jobs: int, max_neurons: float, max_usd: float
) -> dict:
    """Pure leasing decision: sensitivity refusal + cap reservation.

    Oracle: no ineligible row is ever selected, selected totals never
    exceed the caps, and selection is a prefix of the lease order.
    """
    selected, refused, skipped_cap = [], 0, 0
    neurons = usd = 0.0
    for row in rows:
        if not eligible(row.get("sensitivity")):
            refused += 1
            continue
        text = chunk_input(row.get("text"))
        if len(text) < MIN_TEXT_CHARS:
            continue
        n, u = est_neurons(text), est_usd_list(text)
        if (
            len(selected) >= max_jobs
            or neurons + n > max_neurons
            or (max_usd > 0 and usd + u > max_usd)
        ):
            skipped_cap += 1
            break
        selected.append({**row, "text": text, "est_neurons": n, "est_usd_list": u})
        neurons += n
        usd += u
    return {
        "selected": selected,
        "refused_sensitive": refused,
        "skipped_cap": skipped_cap,
        "est_neurons": neurons,
        "est_usd_list": usd,
    }


def _choice(answer) -> tuple[str | None, float | None]:
    """Normalize Clef/router answer shapes to (choice, probability)."""
    if isinstance(answer, str):
        return answer, None
    if not isinstance(answer, dict):
        return None, None
    choice = answer.get("choice") or answer.get("value")
    probs = answer.get("probabilities") or {}
    prob = probs.get(choice) if choice else None
    if prob is None:
        prob = answer.get("probability")
    if prob is None and choice:
        # Router chat fallbacks report confidence, not probabilities.
        prob = answer.get("confidence")
    try:
        prob = float(prob) if prob is not None else None
    except (TypeError, ValueError):
        prob = None
    return (str(choice) if choice else None), prob


def parse_answers(answers) -> dict | None:
    """Validate a decision answer into a topic/tag stamp, or None."""
    if not isinstance(answers, dict):
        return None
    tags, tag_probs = [], {}
    for key, floor in (
        ("primary_tag", PRIMARY_TAG_FLOOR),
        ("secondary_tag", TAG_PROBABILITY_FLOOR),
        ("tertiary_tag", TAG_PROBABILITY_FLOOR),
    ):
        tag, prob = _choice(answers.get(key))
        if tag in TAGS and tag not in tags and (prob is None or prob >= floor):
            tags.append(tag)
            if prob is not None:
                tag_probs[tag] = round(prob, 4)
    if not tags:
        return None
    topic, topic_prob = _choice(answers.get("topic"))
    if topic in TOPICS:
        source = "model"
    else:
        topic = TAG_TOPIC[tags[0]]
        topic_prob = tag_probs.get(tags[0])
        source = "tag-taxonomy"
    return {
        "topic": topic,
        "topic_source": source,
        "tags": tags,
        "topic_confidence": (round(topic_prob, 4) if topic_prob is not None else None),
        "tag_confidences": tag_probs,
    }


def summarize_spotcheck(result_jsons: list[str]) -> dict:
    """Counts-only quality metrics over a sample of stamps."""
    topics, tags = Counter(), Counter()
    valid = low_conf = empty_tags = 0
    tag_total = 0
    for raw in result_jsons:
        try:
            r = json.loads(raw)
        except (TypeError, ValueError):
            continue
        if r.get("topic") in TOPICS and isinstance(r.get("tags"), list):
            valid += 1
            topics[r["topic"]] += 1
            good = [t for t in r["tags"] if t in TAGS]
            tags.update(good)
            tag_total += len(good)
            if not good:
                empty_tags += 1
            conf = r.get("topic_confidence")
            if conf is not None and conf < 0.20:
                low_conf += 1
    n = len(result_jsons)
    return {
        "sampled": n,
        "valid": valid,
        "valid_rate": round(valid / n, 4) if n else None,
        "avg_tags": round(tag_total / valid, 3) if valid else None,
        "empty_tags": empty_tags,
        "low_topic_confidence": low_conf,
        "topics": dict(topics.most_common(8)),
        "tags": dict(tags.most_common(12)),
    }


# ---------------------------------------------------------------- store --


def ensure_schema(db: Turso) -> None:
    for ddl in RECORD_DDL + BATCH_DDL:
        db.execute(ddl)


def census(db: Turso) -> dict:
    rows = db.execute(
        "SELECT sensitivity, COUNT(*) AS n FROM chunks GROUP BY sensitivity"
    )
    by_sens = {str(r["sensitivity"]): r["n"] for r in rows}
    scanned = sum(by_sens.values())
    eligible_total = sum(n for s, n in by_sens.items() if eligible(s))
    out = {
        "scanned": scanned,
        "by_sensitivity": by_sens,
        "eligible": eligible_total,
        "refused_sensitive": scanned - eligible_total,
        "tagged": 0,
        "remaining_eligible": eligible_total,
        "pending_batches": 0,
        "pending_items": 0,
    }
    try:
        out["tagged"] = db.execute(
            "SELECT COUNT(*) AS n FROM enrichment_records "
            "WHERE task = ? AND task_version = ? AND schema_hash = ?",
            [TASK, TASK_VERSION, SCHEMA_HASH],
        )[0]["n"]
        out["remaining_eligible"] = eligible_total - out["tagged"]
    except RuntimeError:
        pass
    try:
        pend = db.execute(
            "SELECT COUNT(DISTINCT batch_id) AS b, COUNT(*) AS i "
            "FROM enrichment_batch_items WHERE task = ? "
            "AND schema_hash = ? AND state = 'pending'",
            [TASK, SCHEMA_HASH],
        )[0]
        out["pending_batches"], out["pending_items"] = pend["b"], pend["i"]
    except RuntimeError:
        pass
    return out


def lease(db: Turso, limit: int) -> list[dict]:
    return db.execute(
        """SELECT c.content_hash, c.text, c.sensitivity FROM chunks c
           WHERE c.sensitivity IN ('shareable', 'personal', 'public', 'internal')
             AND LENGTH(c.text) >= ?
             AND NOT EXISTS (
               SELECT 1 FROM enrichment_records e
               WHERE e.content_hash = c.content_hash
                 AND e.task = ? AND e.task_version = ?
                 AND e.schema_hash = ?)
             AND NOT EXISTS (
               SELECT 1 FROM enrichment_batch_items b
               WHERE b.content_hash = c.content_hash
                 AND b.task = ? AND b.schema_hash = ?
                 AND b.state IN ('pending', 'applied'))
             AND NOT EXISTS (
               SELECT 1 FROM enrichment_batch_items f
               WHERE f.content_hash = c.content_hash
                 AND f.task = ? AND f.schema_hash = ?
                 AND f.state = 'failed'
               GROUP BY f.content_hash HAVING COUNT(*) >= ?)
           ORDER BY c.id ASC LIMIT ?""",
        [
            MIN_TEXT_CHARS,
            TASK,
            TASK_VERSION,
            SCHEMA_HASH,
            TASK,
            SCHEMA_HASH,
            TASK,
            SCHEMA_HASH,
            MAX_FAILED_ATTEMPTS,
            limit,
        ],
    )


# ------------------------------------------------------------- transports --


def router_request(
    base: str, token: str, path: str, payload: dict | None = None
) -> dict:
    data = json.dumps(payload).encode() if payload is not None else None
    req = urllib.request.Request(
        f"{base.rstrip('/')}{path}",
        data=data,
        method="POST" if data else "GET",
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            # Default urllib UA trips Cloudflare bot rules (1010).
            "User-Agent": "atlas-tagging/1.0 (+developing-today/code)",
        },
    )
    # Retrieve is idempotent and the router processes synchronously
    # on first retrieve; a truncated body (IncompleteRead, measured
    # 2027-01-02) retries against the stored job.
    attempts = 3 if data is None else 1
    for attempt in range(attempts):
        try:
            with urllib.request.urlopen(req, timeout=300) as resp:
                return json.loads(resp.read())
        except (http.client.IncompleteRead, ConnectionError):
            if attempt == attempts - 1:
                raise
            time.sleep(2 * (attempt + 1))


def router_submit(args, batch_id: str, selected: list[dict]) -> str:
    items = [
        {
            "id": r["content_hash"],
            "kind": "decision",
            "payload": {"state": r["text"], "questions": QUESTIONS},
        }
        for r in selected
    ]
    out = router_request(
        args.router_base,
        os.environ["AI_ROUTER_TOKEN"],
        "/batch/submit",
        {"items": items},
    )
    job = out.get("job_id")
    if not job:
        raise RuntimeError(f"router batch submit returned no job_id: {str(out)[:200]}")
    return str(job)


def direct_decision(text: str) -> dict:
    """One Clef-flash decision via the cf CLI (never wrangler)."""
    body = {"model": ROUTER_MODEL, "state": text, "questions": QUESTIONS}
    # Inline body, not a temp file: parallel cf invocations sharing a
    # small tmpfs exhaust it (measured 2027-01-02, ENOSPC at 12-way).
    proc = subprocess.run(
        ["cf", "ai", "run", INTENDED_MODEL, "--body", json.dumps(body)],
        capture_output=True,
        text=True,
        timeout=180,
        env=os.environ.copy(),
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"cf ai run failed rc={proc.returncode}: "
            f"{(proc.stderr or proc.stdout)[:300]}"
        )
    payload = json.loads(proc.stdout)
    return {
        "answers": payload.get("answers"),
        "provider": "workers-ai",
        "model": INTENDED_MODEL,
        "usage": payload.get("usage") or {},
    }


def choose_transport(args) -> str:
    if args.transport != "auto":
        return args.transport
    return "router" if os.environ.get("AI_ROUTER_TOKEN") else "direct"


# ----------------------------------------------------------------- apply --


def _now() -> str:
    return datetime.now(timezone.utc).isoformat()


def apply_result(db: Turso, batch: dict, item: dict, result: dict) -> bool:
    stamp = parse_answers(result.get("answers"))
    now = _now()
    if stamp is None:
        return False
    provider = str(result.get("provider") or batch["transport"])
    model = str(result.get("model") or INTENDED_MODEL)
    usage = result.get("usage") or {}
    record = {
        **stamp,
        "prompt_version": PROMPT_VERSION,
        "intended_model": INTENDED_MODEL,
        "provider": provider,
        "model": model,
        "transport": batch["transport"],
        "batch_id": batch["batch_id"],
        "est_neurons": round(item["est_neurons"], 4),
        "input_tokens": usage.get("input_tokens"),
    }
    db.execute(
        """INSERT OR IGNORE INTO enrichment_records
           (record_id, content_hash, task, task_version, schema_hash,
            result_json, sensitivity, model_id, confidence, created_at)
           VALUES (?,?,?,?,?,?,?,?,?,?)""",
        [
            job_id(item["content_hash"]),
            item["content_hash"],
            TASK,
            TASK_VERSION,
            SCHEMA_HASH,
            json.dumps(record),
            item["sensitivity"],
            model,
            stamp["topic_confidence"],
            now,
        ],
    )
    db.execute(
        """INSERT INTO enrichment_ledger VALUES (?,?,?,?,?,?,?,?)""",
        [
            batch["batch_id"],
            item["content_hash"],
            provider,
            model,
            int(round(item["est_neurons"])),
            item["est_neurons"] / RESERVE_FACTOR / NEURONS_PER_MTOK * USD_PER_MTOK,
            "done",
            now,
        ],
    )
    db.execute(
        "UPDATE enrichment_batch_items SET state = 'applied', "
        "updated_at = ? WHERE batch_id = ? AND content_hash = ?",
        [now, batch["batch_id"], item["content_hash"]],
    )
    return True


def fail_item(db: Turso, batch: dict, item: dict, outcome: str) -> None:
    now = _now()
    db.execute(
        "UPDATE enrichment_batch_items SET state = 'failed', "
        "updated_at = ? WHERE batch_id = ? AND content_hash = ?",
        [now, batch["batch_id"], item["content_hash"]],
    )
    db.execute(
        """INSERT INTO enrichment_ledger VALUES (?,?,?,?,?,?,?,?)""",
        [
            batch["batch_id"],
            item["content_hash"],
            batch["transport"],
            INTENDED_MODEL,
            int(round(item["est_neurons"])),
            0.0,
            outcome[:120],
            now,
        ],
    )


def finish_batch(db: Turso, batch_id: str) -> dict:
    counts = {
        r["state"]: r["n"]
        for r in db.execute(
            "SELECT state, COUNT(*) AS n FROM enrichment_batch_items "
            "WHERE batch_id = ? GROUP BY state",
            [batch_id],
        )
    }
    pending = counts.get("pending", 0)
    state = "submitted" if pending else "applied" if counts.get("applied") else "failed"
    db.execute(
        "UPDATE enrichment_batches SET state = ?, updated_at = ? WHERE batch_id = ?",
        [state, _now(), batch_id],
    )
    return {
        "batch_id": batch_id,
        "state": state,
        "applied": counts.get("applied", 0),
        "failed": counts.get("failed", 0),
        "pending": pending,
    }


# --------------------------------------------------------------- commands --


def submit(db: Turso, args) -> dict:
    transport = choose_transport(args)
    if not args.dry_run:
        ensure_schema(db)
        pending = census(db)["pending_batches"]
        if pending >= args.max_pending_batches:
            return {
                "submitted": 0,
                "transport": transport,
                "pending_batches": pending,
                "skipped": "pending-backpressure",
            }
    rows = (
        lease(db, args.max_jobs * 2)
        if not args.dry_run
        else db.execute(
            """SELECT content_hash, text, sensitivity FROM chunks
           WHERE sensitivity IN ('shareable', 'personal', 'public', 'internal')
             AND LENGTH(text) >= ? ORDER BY id ASC LIMIT ?""",
            [MIN_TEXT_CHARS, args.max_jobs * 2],
        )
    )
    pick = select_within_caps(
        rows, args.max_jobs, args.max_neurons_per_run, args.max_usd_per_run
    )
    selected = pick["selected"]
    stats = {
        "submitted": len(selected),
        "transport": transport,
        "refused_sensitive": pick["refused_sensitive"],
        "skipped_cap": pick["skipped_cap"],
        "est_neurons": round(pick["est_neurons"], 3),
        "est_usd_list": round(pick["est_usd_list"], 6),
        "dry_run": args.dry_run,
    }
    if args.dry_run or not selected:
        return stats
    batch_id = f"tag-{datetime.now(timezone.utc):%Y%m%dT%H%M%SZ}-{uuid.uuid4().hex[:8]}"
    now = _now()
    db.execute(
        """INSERT INTO enrichment_batches
           (batch_id, task, prompt_version, schema_hash, intended_model,
            transport, router_job_id, state, item_count, est_neurons,
            est_usd_list, created_at, updated_at, error)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,NULL)""",
        [
            batch_id,
            TASK,
            PROMPT_VERSION,
            SCHEMA_HASH,
            INTENDED_MODEL,
            transport,
            None,
            "submitted",
            len(selected),
            pick["est_neurons"],
            pick["est_usd_list"],
            now,
            now,
        ],
    )
    for r in selected:
        db.execute(
            """INSERT OR IGNORE INTO enrichment_batch_items
               (batch_id, content_hash, task, schema_hash, sensitivity,
                est_neurons, state, updated_at)
               VALUES (?,?,?,?,?,?,?,?)""",
            [
                batch_id,
                r["content_hash"],
                TASK,
                SCHEMA_HASH,
                r["sensitivity"],
                r["est_neurons"],
                "pending",
                now,
            ],
        )
    stats["batch_id"] = batch_id
    if transport == "router":
        try:
            router_job = router_submit(args, batch_id, selected)
        except Exception as exc:
            db.execute(
                "UPDATE enrichment_batches SET state = 'failed', "
                "error = ?, updated_at = ? WHERE batch_id = ?",
                [f"{type(exc).__name__}: {exc}"[:300], _now(), batch_id],
            )
            db.execute(
                "UPDATE enrichment_batch_items SET state = 'failed', "
                "updated_at = ? WHERE batch_id = ?",
                [_now(), batch_id],
            )
            raise
        db.execute(
            "UPDATE enrichment_batches SET router_job_id = ?, "
            "updated_at = ? WHERE batch_id = ?",
            [router_job, _now(), batch_id],
        )
        stats["router_job_id"] = router_job
    return stats


def retrieve_batch(db: Turso, args, batch: dict) -> dict:
    items = db.execute(
        "SELECT * FROM enrichment_batch_items WHERE batch_id = ? "
        "AND state = 'pending' ORDER BY content_hash",
        [batch["batch_id"]],
    )
    stats = {
        "batch_id": batch["batch_id"],
        "transport": batch["transport"],
        "tagged": 0,
        "failed": 0,
        "refused_sensitive": 0,
    }
    if not items:
        return {**stats, **finish_batch(db, batch["batch_id"])}
    if batch["transport"] == "router":
        job = router_request(
            args.router_base,
            os.environ["AI_ROUTER_TOKEN"],
            f"/batch/{batch['router_job_id']}/retrieve",
        )
        results = job.get("results") or {}
        for item in items:
            result = results.get(item["content_hash"])
            if not result or result.get("error"):
                fail_item(db, batch, item, f"failed:router:{str(result)[:80]}")
                stats["failed"] += 1
            elif apply_result(db, batch, item, result):
                stats["tagged"] += 1
            else:
                fail_item(db, batch, item, "failed:unusable-answers")
                stats["failed"] += 1
    else:

        def work(item):
            rows = db.execute(
                "SELECT text, sensitivity FROM chunks WHERE content_hash = ? LIMIT 1",
                [item["content_hash"]],
            )
            if not rows or not eligible(rows[0]["sensitivity"]):
                return item, None, "refused"
            return item, direct_decision(chunk_input(rows[0]["text"])), None

        with ThreadPoolExecutor(max_workers=args.parallel) as pool:
            futures = {pool.submit(work, i): i for i in items}
            for fut in as_completed(futures):
                try:
                    item, result, refusal = fut.result()
                except Exception as exc:
                    fail_item(db, batch, futures[fut], f"failed:{type(exc).__name__}")
                    stats["failed"] += 1
                    print(
                        json.dumps(
                            {"failed": type(exc).__name__, "detail": str(exc)[:200]}
                        ),
                        file=sys.stderr,
                    )
                    continue
                if refusal:
                    fail_item(db, batch, item, "refused:sensitivity")
                    stats["refused_sensitive"] += 1
                elif result and apply_result(db, batch, item, result):
                    stats["tagged"] += 1
                else:
                    fail_item(db, batch, item, "failed:unusable-answers")
                    stats["failed"] += 1
    return {**stats, **finish_batch(db, batch["batch_id"])}


def retrieve(db: Turso, args) -> dict:
    ensure_schema(db)
    batches = db.execute(
        "SELECT * FROM enrichment_batches WHERE task = ? "
        "AND schema_hash = ? AND state = 'submitted' "
        "ORDER BY created_at ASC LIMIT ?",
        [TASK, SCHEMA_HASH, args.max_batches],
    )
    out = {"batches": [], "tagged": 0, "failed": 0, "refused_sensitive": 0}
    for batch in batches:
        if batch["transport"] == "router" and not os.environ.get("AI_ROUTER_TOKEN"):
            out["batches"].append(
                {"batch_id": batch["batch_id"], "skipped": "router-token-absent"}
            )
            continue
        try:
            stats = retrieve_batch(db, args, batch)
        except urllib.error.HTTPError as exc:
            if exc.code != 404:
                raise
            # Router results expire after 7 days: fail the manifest so
            # its chunks re-lease instead of pending forever.
            db.execute(
                "UPDATE enrichment_batch_items SET state = 'failed', "
                "updated_at = ? WHERE batch_id = ? AND state = 'pending'",
                [_now(), batch["batch_id"]],
            )
            stats = {
                "batch_id": batch["batch_id"],
                "tagged": 0,
                "failed": 0,
                "refused_sensitive": 0,
                **finish_batch(db, batch["batch_id"]),
                "error": "router-batch-expired",
            }
        out["batches"].append(stats)
        for k in ("tagged", "failed", "refused_sensitive"):
            out[k] += stats.get(k, 0)
    return out


def spot_check(db: Turso, sample: int, seed: int) -> dict:
    total = db.execute(
        "SELECT COUNT(*) AS n FROM enrichment_records WHERE task = ? "
        "AND task_version = ? AND schema_hash = ?",
        [TASK, TASK_VERSION, SCHEMA_HASH],
    )[0]["n"]
    if not total:
        return {"sampled": 0, "tagged_total": 0}
    offset = seed % max(1, total - sample + 1) if total > sample else 0
    rows = db.execute(
        "SELECT result_json FROM enrichment_records WHERE task = ? "
        "AND task_version = ? AND schema_hash = ? "
        "ORDER BY record_id LIMIT ? OFFSET ?",
        [TASK, TASK_VERSION, SCHEMA_HASH, sample, offset],
    )
    return {
        "tagged_total": total,
        "seed": seed,
        **summarize_spotcheck([r["result_json"] for r in rows]),
    }


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "command", choices=["census", "submit", "retrieve", "run", "spot-check"]
    )
    p.add_argument("--db", default=DEFAULT_DB)
    p.add_argument("--max-jobs", type=int, default=50)
    p.add_argument(
        "--max-neurons-per-run",
        type=float,
        default=375.0,
        help="free-allocation cap; leasing stops beyond it",
    )
    p.add_argument(
        "--max-usd-per-run",
        type=float,
        default=0.0,
        help="0 = free-allocation-only (neuron cap binds)",
    )
    p.add_argument("--max-pending-batches", type=int, default=4)
    p.add_argument("--max-batches", type=int, default=4)
    p.add_argument("--parallel", type=int, default=8)
    p.add_argument("--transport", choices=["auto", "router", "direct"], default="auto")
    p.add_argument(
        "--router-base", default=os.environ.get("AI_ROUTER_BASE", DEFAULT_ROUTER_BASE)
    )
    p.add_argument("--sample", type=int, default=20)
    p.add_argument("--seed", type=int, default=37138)
    p.add_argument(
        "--dry-run",
        action="store_true",
        help="lease + estimate only; no provider calls/writes",
    )
    args = p.parse_args(argv)
    if not os.environ.get("ATLAS_TURSO_TOKEN"):
        print("ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2
    transport = choose_transport(args)
    if args.command in ("submit", "run") and not args.dry_run:
        if transport == "router" and not os.environ.get("AI_ROUTER_TOKEN"):
            print("AI_ROUTER_TOKEN not set for router transport", file=sys.stderr)
            return 2
        if transport == "direct" and not (
            os.environ.get("CLOUDFLARE_API_TOKEN")
            and os.environ.get("CLOUDFLARE_ACCOUNT_ID")
        ):
            print(
                "CLOUDFLARE_API_TOKEN / CLOUDFLARE_ACCOUNT_ID not set "
                "for direct transport",
                file=sys.stderr,
            )
            return 2
    db = Turso(shard_host(args.db), os.environ["ATLAS_TURSO_TOKEN"])
    started = int(time.time())
    if args.command == "census":
        print(
            json.dumps(
                {
                    "db": args.db,
                    "task": TASK,
                    "prompt_version": PROMPT_VERSION,
                    "schema_hash": SCHEMA_HASH,
                    **census(db),
                }
            )
        )
        return 0
    if args.command == "spot-check":
        print(json.dumps({"db": args.db, **spot_check(db, args.sample, args.seed)}))
        return 0
    if args.command == "submit":
        print(json.dumps({"run_id": f"tagging-{started}", **submit(db, args)}))
        return 0
    if args.command == "retrieve":
        out = retrieve(db, args)
        print(json.dumps({"run_id": f"tagging-{started}", **out}))
        # Partial per-item failure is normal (retried under
        # MAX_FAILED_ATTEMPTS); only a total failure is an error.
        return 0 if out["tagged"] > 0 or out["failed"] == 0 else 1
    # run: drain cross-session pending first, then one capped batch.
    if args.dry_run:
        print(json.dumps({"run_id": f"tagging-{started}", **submit(db, args)}))
        return 0
    drained = retrieve(db, args)
    submitted = submit(db, args)
    applied = (
        retrieve(db, args)
        if submitted.get("submitted")
        else {"batches": [], "tagged": 0, "failed": 0, "refused_sensitive": 0}
    )
    after = census(db)
    print(
        json.dumps(
            {
                "run_id": f"tagging-{started}",
                "task": TASK,
                "prompt_version": PROMPT_VERSION,
                "schema_hash": SCHEMA_HASH,
                "model": INTENDED_MODEL,
                "transport": submitted["transport"],
                "scanned": after["scanned"],
                "tagged_this_run": drained["tagged"] + applied["tagged"],
                "tagged_total": after["tagged"],
                "failed": drained["failed"] + applied["failed"],
                "refused_sensitive": after["refused_sensitive"],
                "remaining_eligible": after["remaining_eligible"],
                "pending_batches": after["pending_batches"],
                "pending_items": after["pending_items"],
                "submitted": submitted,
                "drained": drained,
                "applied": applied,
                "spot_check": spot_check(db, args.sample, args.seed),
            }
        )
    )
    tagged = drained["tagged"] + applied["tagged"]
    failed = drained["failed"] + applied["failed"]
    return 0 if tagged > 0 or failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
