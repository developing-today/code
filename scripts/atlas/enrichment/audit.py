#!/usr/bin/env python3
"""Atlas enrichment quality/coverage audit (#37138, lane 8/8).

Read-only, counts only. For each shard/store it reports, per
enrichment task: stamped vs unstamped eligible chunks, coverage %,
sensitivity violations (must be 0), orphan stamps, and stale stamps
(superseded task_version/schema_hash, or older than --stale-days).
Deterministic-lane stamp tables (tags, entity links, dedup
decisions, session-label emptiness) are counted when present, so one
report covers every lane. Exit 1 when any sensitivity violation is
found, so a scheduled run fails loudly instead of drifting.

Sensitivity rule (same as enrich.py): only `shareable` / `personal`
(legacy) or `public` / `internal` (canonical) chunks may carry
hosted-model enrichment records. A record whose own
sensitivity stamp, or whose joined chunk's sensitivity, is anything
else (including NULL/unknown/excluded_personal_life) is a violation.

Secrets arrive by environment only (ATLAS_TURSO_TOKEN, or
ATLAS_TURSO_TOKENS_JSON mapping shard name -> token for per-shard
tokens), fetched by name by the caller. Values are never logged;
output is counts only, never chunk text.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import datetime, timedelta, timezone

from enrich import ELIGIBLE, SCHEMA_HASH, TASK, TASK_VERSION, Turso, shard_host

# Current stamp identity per hosted task: records stamped under any
# other (task_version, schema_hash) are stale (superseded schema).
# The summary identity is imported lazily so this module stays
# importable where summaries.py's cf-CLI helpers are irrelevant.
def current_stamps() -> dict[str, tuple[int, str]]:
    stamps = {TASK: (TASK_VERSION, SCHEMA_HASH)}
    try:
        import summaries

        stamps[summaries.TASK] = (summaries.TASK_VERSION, summaries.SCHEMA_HASH)
    except Exception:
        pass
    return stamps


DEFAULT_SHARDS = ["atlas-core-internal-content"]
ELIGIBLE_SQL = "('shareable','personal','public','internal')"


def coverage_pct(stamped: int, eligible: int) -> float:
    if eligible <= 0:
        return 100.0
    return round(100.0 * stamped / eligible, 4)


def is_stale(task: str, task_version, schema_hash, stamps: dict) -> bool:
    current = stamps.get(task)
    if current is None:
        return False  # unknown task: reported, not judged stale
    return (task_version, schema_hash) != current


def _one(db: Turso, sql: str, args: list | None = None) -> int:
    rows = db.execute(sql, args)
    return int(rows[0]["n"]) if rows else 0


def audit_shard(db: Turso, name: str, stale_days: int, now: datetime) -> dict:
    by_sensitivity = {
        str(r["sensitivity"]): r["n"]
        for r in db.execute(
            "SELECT sensitivity, COUNT(*) AS n FROM chunks GROUP BY sensitivity"
        )
    }
    total = sum(by_sensitivity.values())
    eligible = sum(n for s, n in by_sensitivity.items() if s in ELIGIBLE)
    tables = {
        r["name"]
        for r in db.execute(
            "SELECT name FROM sqlite_master WHERE type='table'"
        )
    }
    out: dict = {
        "shard": name,
        "chunks_total": total,
        "by_sensitivity": by_sensitivity,
        "eligible": eligible,
        "ineligible": total - eligible,
        "tasks": {},
        "violations": 0,
        "deterministic": {},
    }
    stamps = current_stamps()
    cutoff = (now - timedelta(days=stale_days)).isoformat()
    if "enrichment_records" in tables:
        task_rows = db.execute(
            "SELECT task, task_version, schema_hash, model_id, "
            "COUNT(*) AS n, COUNT(DISTINCT content_hash) AS hashes, "
            "MIN(created_at) AS oldest, MAX(created_at) AS newest "
            "FROM enrichment_records "
            "GROUP BY task, task_version, schema_hash, model_id"
        )
        for r in task_rows:
            task = out["tasks"].setdefault(
                r["task"],
                {
                    "records": 0,
                    "stamped_eligible": 0,
                    "unstamped_eligible": eligible,
                    "coverage_pct": 0.0,
                    "violations": 0,
                    "orphan_records": 0,
                    "stale_version_records": 0,
                    "stale_age_records": 0,
                    "oldest_stamp": None,
                    "newest_stamp": None,
                    "models": {},
                },
            )
            task["records"] += r["n"]
            task["models"][r["model_id"]] = (
                task["models"].get(r["model_id"], 0) + r["n"]
            )
            if is_stale(r["task"], r["task_version"], r["schema_hash"], stamps):
                task["stale_version_records"] += r["n"]
            for key, col in (("oldest_stamp", "oldest"), ("newest_stamp", "newest")):
                val = r[col]
                if val and (task[key] is None or (val < task[key]) == (key == "oldest_stamp")):
                    task[key] = val
        for task_name, task in out["tasks"].items():
            task["stamped_eligible"] = _one(
                db,
                "SELECT COUNT(DISTINCT e.content_hash) AS n "
                "FROM enrichment_records e "
                "JOIN chunks c ON c.content_hash = e.content_hash "
                f"WHERE e.task = ? AND c.sensitivity IN {ELIGIBLE_SQL}",
                [task_name],
            )
            task["unstamped_eligible"] = eligible - task["stamped_eligible"]
            task["coverage_pct"] = coverage_pct(task["stamped_eligible"], eligible)
            # Violation = record stamp or joined chunk outside the
            # eligible set. Orphans (no chunk) are counted apart:
            # they cannot prove eligibility, so they are not clean.
            task["violations"] = _one(
                db,
                "SELECT COUNT(*) AS n FROM enrichment_records e "
                "LEFT JOIN chunks c ON c.content_hash = e.content_hash "
                "WHERE e.task = ? AND ("
                f"  e.sensitivity NOT IN {ELIGIBLE_SQL} "
                f"  OR (c.content_hash IS NOT NULL AND "
                f"      (c.sensitivity NOT IN {ELIGIBLE_SQL} "
                "       OR c.sensitivity IS NULL)))",
                [task_name],
            )
            task["orphan_records"] = _one(
                db,
                "SELECT COUNT(*) AS n FROM enrichment_records e "
                "WHERE e.task = ? AND NOT EXISTS "
                "(SELECT 1 FROM chunks c WHERE c.content_hash = e.content_hash)",
                [task_name],
            )
            task["stale_age_records"] = _one(
                db,
                "SELECT COUNT(*) AS n FROM enrichment_records "
                "WHERE task = ? AND created_at < ?",
                [task_name, cutoff],
            )
            out["violations"] += task["violations"]
    if "enrichment_ledger" in tables:
        day_ago = (now - timedelta(days=1)).isoformat()
        out["ledger_neurons_24h"] = _one(
            db,
            "SELECT COALESCE(SUM(est_neurons),0) AS n FROM enrichment_ledger "
            "WHERE created_at >= ?",
            [day_ago],
        )
        out["ledger_rows"] = _one(
            db, "SELECT COUNT(*) AS n FROM enrichment_ledger"
        )
    det = out["deterministic"]
    if "enrichment_tags" in tables:
        rows = db.execute(
            "SELECT COUNT(*) AS n, COUNT(DISTINCT session_id) AS sessions "
            "FROM enrichment_tags"
        )
        det["tag_rows"] = rows[0]["n"]
        det["tag_sessions"] = rows[0]["sessions"]
    if "entity_link_state" in tables:
        det["entity_stamped_chunks"] = _one(
            db, "SELECT COUNT(*) AS n FROM entity_link_state"
        )
        det["entity_coverage_pct"] = coverage_pct(
            det["entity_stamped_chunks"], eligible
        )
    if "chunk_entity_links" in tables:
        det["entity_links"] = _one(
            db, "SELECT COUNT(*) AS n FROM chunk_entity_links"
        )
    if "entities" in tables:
        det["entities"] = _one(db, "SELECT COUNT(*) AS n FROM entities")
    if "atlas_dedup_decisions" in tables:
        det["dedup_decisions"] = {
            r["decision"]: r["n"]
            for r in db.execute(
                "SELECT decision, COUNT(*) AS n FROM atlas_dedup_decisions "
                "GROUP BY decision"
            )
        }
    if "atlas_session_summaries" in tables:
        det["session_summaries"] = _one(
            db, "SELECT COUNT(*) AS n FROM atlas_session_summaries")
        # Violation = summary stamp, session stamp, or label stamp
        # outside the eligible set (or a missing join partner).
        sess_violations = _one(
            db,
            "SELECT COUNT(*) AS n FROM atlas_session_summaries a "
            "LEFT JOIN sessions s ON s.id = a.session_id "
            "LEFT JOIN session_labels l ON l.session_id = a.session_id "
            f"WHERE a.sensitivity NOT IN {ELIGIBLE_SQL} "
            f"OR a.label_sensitivity NOT IN {ELIGIBLE_SQL} "
            "OR s.id IS NULL OR l.session_id IS NULL "
            f"OR s.sensitivity NOT IN {ELIGIBLE_SQL} "
            "OR s.sensitivity IS NULL "
            f"OR l.sensitivity NOT IN {ELIGIBLE_SQL} "
            "OR l.sensitivity IS NULL",
        )
        det["session_summary_violations"] = sess_violations
        out["violations"] += sess_violations
    if "session_labels" in tables:
        rows = db.execute(
            "SELECT COUNT(*) AS n, "
            "SUM(topics IN ('','[]') OR topics IS NULL) AS empty_topics, "
            "SUM(projects IN ('','[]') OR projects IS NULL) AS empty_projects "
            "FROM session_labels"
        )
        det["session_labels"] = rows[0]["n"]
        det["empty_topics"] = rows[0]["empty_topics"] or 0
        det["empty_projects"] = rows[0]["empty_projects"] or 0
    return out


def token_for(name: str, tokens_json: str, fallback: str) -> str:
    if tokens_json:
        try:
            mapping = json.loads(tokens_json)
        except json.JSONDecodeError:
            mapping = {}
        if isinstance(mapping, dict) and mapping.get(name):
            return str(mapping[name])
    return fallback


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--shards", default=",".join(DEFAULT_SHARDS))
    p.add_argument("--stale-days", type=int, default=30)
    args = p.parse_args(argv)
    fallback = os.environ.get("ATLAS_TURSO_TOKEN", "")
    tokens_json = os.environ.get("ATLAS_TURSO_TOKENS_JSON", "")
    if not fallback and not tokens_json:
        print("ATLAS_TURSO_TOKEN not set", file=sys.stderr)
        return 2
    now = datetime.now(timezone.utc)
    totals = {"shards": 0, "chunks_total": 0, "eligible": 0, "violations": 0}
    for name in [s.strip() for s in args.shards.split(",") if s.strip()]:
        token = token_for(name, tokens_json, fallback)
        if not token:
            print(json.dumps({"shard": name, "error": "no_token_for_shard"}))
            totals["violations"] += 1
            continue
        report = audit_shard(Turso(shard_host(name), token), name,
                             args.stale_days, now)
        print(json.dumps(report))
        totals["shards"] += 1
        totals["chunks_total"] += report["chunks_total"]
        totals["eligible"] += report["eligible"]
        totals["violations"] += report["violations"]
    print(json.dumps({"totals": totals}))
    return 1 if totals["violations"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
