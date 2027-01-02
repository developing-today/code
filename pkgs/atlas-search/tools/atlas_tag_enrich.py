#!/usr/bin/env python3
"""Atlas after-the-fact tagging enrichment (#37138, lane 3/8).

Deterministic keyword-taxonomy tagging over the tier content stores
(atlas-core-<tier>-content). $0: no hosted model, no GCP/Workers-AI
spend; record text never leaves this process, so every tier including
secret-bearing can be tagged in place. Existing scheme-1.0
session_labels are never overwritten except filling EMPTY topics /
projects from the derived tags.

Writes, per store (additive, idempotent, resumable):
  enrichment_tags(session_id, dimension, values_json, scores_json,
                  method, scheme, updated_at)  PK(session_id, dimension, method)
  enrichment_runs(run_id, method, started_at, finished_at, scanned,
                  written, filled_topics, filled_projects)

Reruns recompute and REPLACE the same method's rows, so the loop can
run constantly against new data; --only-untagged skips sessions already
stamped by this method (the steady-state cadence mode) and fetches
message heads per session through idx_messages_session_id (live since
2027-01-02, plan SEARCH), so a bounded --limit batch touches only the
new sessions instead of rescanning messages. Sensitivity gate: on the
internal store, sensitive/private/local-only/secret-bearing sessions
are refused (counted, never stamped); the secret store is tagged in
place only, text never leaving this process either way.

Tokens are resolved by NAME via `fleet secrets get <name>` and never
printed. Dry-run is the default; --execute writes.
"""

from __future__ import annotations

import argparse
import base64
import collections
import json
import re
import subprocess
import sys
import time
import urllib.request
import uuid
from datetime import datetime, timezone

METHOD = "deterministic-keyword-v1"
SCHEME = "enrichment-tags-1.0"
ORG_HOST = "dezren39.aws-us-east-1.turso.io"
STORES = {
    "internal": "turso.atlas-core-internal-content-token",
    "secret": "turso.atlas-core-secret-content-token",
}

# tag -> (coarse topic it evidences, keyword alternatives)
TAXONOMY: dict[str, tuple[str, list[str]]] = {
    "rust": ("fleet-repos", ["rust", "cargo", "crate", "rustc", "clippy"]),
    "go": ("fleet-repos", ["golang", "go module", "goroutine"]),
    "python": ("fleet-repos", ["python", "pytest", "pip install"]),
    "typescript": ("fleet-repos", ["typescript", "tsconfig", "npm", "bun", "node.js"]),
    "nix": (
        "infra-nix",
        ["nixos", "nixpkgs", "flake.nix", "nix build", "home-manager", "derivation"],
    ),
    "github-ci": (
        "fleet-repos",
        ["github actions", "workflow", "pull request", "merge queue", "ci run"],
    ),
    "cloudflare": (
        "cloudflare",
        [
            "cloudflare",
            "workers ai",
            "durable object",
            "r2 bucket",
            "d1 database",
            "wrangler",
        ],
    ),
    "turso": ("fleet-repos", ["turso", "libsql", "hrana"]),
    "database": (
        "fleet-repos",
        ["postgres", "postgresql", "sqlite", "sql query", "database migration"],
    ),
    "atlas-search": (
        "fleet-repos",
        [
            "atlas-search",
            "atlas search",
            "embedding",
            "vector search",
            "bm25",
            "reranker",
        ],
    ),
    "id-platform": (
        "fleet-repos",
        ["id-graph", "launchpad", "passkey", "oidc", "oauth", "sso login"],
    ),
    "opencode": ("agent-tooling", ["opencode", "openchamber"]),
    "agent-orchestration": (
        "agent-tooling",
        ["subagent", "orchestrat", "dispatch", "worktree", "lane "],
    ),
    "llm-models": (
        "models-and-plans",
        ["llm", "gpt-", "claude", "gemini", "deepseek", "quota", "token budget"],
    ),
    "mcp": ("agent-tooling", ["mcp server", "model context protocol", "mcpx"]),
    "android": ("fleet-repos", ["android", "apk", "kotlin", "gradle"]),
    "security": (
        "security",
        [
            "vulnerabilit",
            "cve-",
            "secret scan",
            "credential",
            "encryption",
            "threat model",
        ],
    ),
    "networking": (
        "home-lab",
        ["tailscale", "wireguard", "router", "wi-fi", "wifi", "dns", "vlan"],
    ),
    "home-lab": (
        "home-lab",
        ["home lab", "homelab", "kubernetes", "k3s", "proxmox", "ceph", "cluster node"],
    ),
    "laptop-hardware": (
        "home-lab",
        ["framework laptop", "amd-6", "bios", "firmware", "battery", "dock"],
    ),
    "finances": (
        "finances",
        [
            "budget",
            "invoice",
            "tax return",
            "bank account",
            "credit card",
            "mortgage",
            "fidelity",
            "401k",
            "debt",
        ],
    ),
    "health": (
        "health",
        [
            "doctor",
            "clinic",
            "prescription",
            "symptom",
            "blood pressure",
            "therapy",
            "dentist",
        ],
    ),
    "pets": (
        "people-pets",
        [
            "veterinary",
            "vet visit",
            "ronnie",
            "mary the dog",
            "oliver the cat",
            "min pin",
            "pinscher",
        ],
    ),
    "family": ("people-pets", ["joyce", "knitting", "anniversary", "birthday"]),
    "travel": ("travel", ["flight", "hotel", "itinerary", "airport", "road trip"]),
    "media": ("media", ["podcast", "youtube", "spotify", "movie", "album", "playlist"]),
    "writing-docs": (
        "content",
        ["documentation", "readme", "book chapter", "mdbook", "blog post"],
    ),
    "research": (
        "content",
        ["research", "paper", "benchmark", "evaluation", "experiment"],
    ),
    "design": (
        "content",
        ["design doc", "architecture", "specification", "rfc", "tradeoff"],
    ),
    "debugging": (
        "fleet-repos",
        ["stack trace", "bug fix", "regression", "root cause", "failing test"],
    ),
    "deployment": (
        "infra-nix",
        ["deploy", "release", "rollback", "production", "uptime"],
    ),
    "backup": ("infra-nix", ["backup", "restore", "snapshot", "archive", "r2 "]),
    "scheduling": (
        "personal-admin",
        ["calendar", "appointment", "reminder", "schedule", "cron"],
    ),
    "email-comms": ("personal-admin", ["email", "inbox", "slack message", "discord"]),
    "shopping": (
        "personal-admin",
        ["order", "purchase", "price", "amazon", "delivery"],
    ),
    "work-engineering": (
        "work-engineering",
        ["vertex", "sprint", "standup", "oncall", "on-call", "incident"],
    ),
    "ai-subscriptions": (
        "models-and-plans",
        ["subscription", "plan quota", "rate limit", "api key", "billing"],
    ),
    "git-history": (
        "fleet-repos",
        ["git rebase", "cherry-pick", "force push", "commit history", "merge conflict"],
    ),
    "testing": (
        "fleet-repos",
        ["unit test", "property-based", "test suite", "coverage", "oracle"],
    ),
    "performance": (
        "fleet-repos",
        ["latency", "throughput", "profil", "benchmark", "optimization", "p99"],
    ),
}
PROJECT_KEYWORDS = {
    "opencode": ["opencode"],
    "openchamber": ["openchamber"],
    "darwin-nix": ["darwin-nix"],
    "mcpx": ["mcpx"],
    "atlas": ["atlas-search", "atlas search"],
    "id-platform": ["id-platform", "launchpad"],
    "zettel": ["zettel"],
    "hatch-personal": ["hatch-personal"],
    "code": ["developing-today/code"],
}
_COMPILED = {
    tag: re.compile(
        r"(?<![a-z0-9])(" + "|".join(re.escape(k) for k in kws) + r")", re.I
    )
    for tag, (_, kws) in TAXONOMY.items()
}


def tag_record(title: str, head: str) -> tuple[list[str], dict[str, int]]:
    """Score taxonomy tags; title hits weigh 3x. Keep score>=2, cap 8."""
    scores: dict[str, int] = {}
    for tag, rx in _COMPILED.items():
        s = 3 * len(rx.findall(title or "")) + len(rx.findall(head or ""))
        if s >= 2:
            scores[tag] = s
    ranked = sorted(scores.items(), key=lambda kv: (-kv[1], kv[0]))[:8]
    return [t for t, _ in ranked], dict(ranked)


def coarse_topics(tags: list[str]) -> list[str]:
    out: list[str] = []
    for t in tags:
        topic = TAXONOMY[t][0]
        if topic not in out:
            out.append(topic)
    return out[:3]


def project_hits(title: str, head: str) -> list[str]:
    text = f"{title}\n{head}".lower()
    return [p for p, kws in PROJECT_KEYWORDS.items() if any(k in text for k in kws)][:3]


# ------------------------------------------------------------------ turso --
def secret(name: str) -> str:
    r = subprocess.run(
        ["fleet", "secrets", "get", name], capture_output=True, text=True, timeout=60
    )
    if r.returncode != 0 or not r.stdout.strip():
        raise SystemExit(f"secret by name {name!r} did not resolve")
    return r.stdout.strip()


def _arg(x):
    if x is None:
        return {"type": "null"}
    if isinstance(x, int):
        return {"type": "integer", "value": str(x)}
    if isinstance(x, float):
        return {"type": "float", "value": x}
    return {"type": "text", "value": str(x)}


def _val(v):
    if v is None or v.get("type") == "null":
        return None
    if v["type"] == "integer":
        return int(v["value"])
    if v["type"] == "float":
        return float(v["value"])
    if v["type"] == "blob":
        return base64.b64decode(v["base64"])
    return v["value"]


def pipeline(host: str, token: str, stmts, attempts: int = 3):
    reqs = [
        {"type": "execute", "stmt": {"sql": s, "args": [_arg(a) for a in args]}}
        for s, args in stmts
    ]
    reqs.append({"type": "close"})
    body = json.dumps({"requests": reqs}).encode()
    last = None
    for attempt in range(attempts):
        req = urllib.request.Request(
            f"https://{host}/v2/pipeline", data=body, method="POST"
        )
        req.add_header("Authorization", f"Bearer {token}")
        req.add_header("Content-Type", "application/json")
        try:
            with urllib.request.urlopen(req, timeout=900) as resp:
                out = json.loads(resp.read().decode())
            break
        except Exception as e:  # transient gateway / MVCC contention
            last = e
            if attempt == attempts - 1:
                raise
            time.sleep(min(60, 5 * (2**attempt)))
    results = []
    for res in out.get("results", []):
        if res.get("type") == "error":
            raise RuntimeError(f"SQL error: {res['error'].get('message')}")
        result = res.get("response", {}).get("result")
        if result is None:
            results.append(None)
            continue
        cols = [c["name"] for c in result.get("cols", [])]
        results.append(
            [
                {cols[i]: _val(v) for i, v in enumerate(row)}
                for row in result.get("rows", [])
            ]
        )
    return results


def query(host, token, sql, args=()):
    return pipeline(host, token, [(sql, args)])[0]


DDL = [
    (
        "CREATE TABLE IF NOT EXISTS enrichment_tags ("
        "session_id TEXT NOT NULL, dimension TEXT NOT NULL, values_json TEXT NOT NULL,"
        " scores_json TEXT, method TEXT NOT NULL, scheme TEXT NOT NULL, updated_at TEXT NOT NULL,"
        " PRIMARY KEY (session_id, dimension, method))",
        (),
    ),
    (
        "CREATE TABLE IF NOT EXISTS enrichment_runs ("
        "run_id TEXT PRIMARY KEY, method TEXT NOT NULL, started_at TEXT NOT NULL,"
        " finished_at TEXT, scanned INTEGER, written INTEGER,"
        " filled_topics INTEGER, filled_projects INTEGER)",
        (),
    ),
]

SESSIONS_SQL = """
SELECT s.id, s.title, s.source_path, l.kind, l.client, l.topics, l.projects,
       l.sensitivity
FROM sessions s JOIN session_labels l ON l.session_id = s.id
ORDER BY s.id LIMIT ? OFFSET ?
"""
# Full-corpus reruns page heads with one GROUP BY scan by session_id
# (~119s per 20k sessions measured). Bounded --only-untagged batches
# instead use HEAD_ONE_SQL per session: idx_messages_session_id is live
# on both content stores (verified 2027-01-02, EXPLAIN QUERY PLAN reads
# SEARCH messages USING INDEX idx_messages_session_id).
HEAD_ONE_SQL = (
    "SELECT substr(text, 1, 700) AS t FROM messages"
    " WHERE session_id = ? AND seq < 4 ORDER BY seq"
)
HEAD_SQL = """
SELECT session_id,
       substr(group_concat(substr(text, 1, 700), ' '), 1, 2500) AS head
FROM messages WHERE seq < 4
GROUP BY session_id ORDER BY session_id LIMIT ? OFFSET ?
"""


def empty_json(v) -> bool:
    return v is None or str(v).strip() in ("", "[]", "null")


REFUSED_SENSITIVITY = {"sensitive", "private", "local-only", "secret-bearing", "secret"}


def sensitivity_allowed(tier: str, sensitivity) -> bool:
    """Internal store refuses sensitive tiers; secret store tags in place."""
    if tier == "secret":
        return True
    return str(sensitivity or "").strip().lower() not in REFUSED_SENSITIVITY


def select_targets(sessions, stamped_ids, empty_ids, only_empty, limit):
    """Bounded-batch target ids, sorted: unstamped, or stamped-empty
    for the head-text upgrade pass. Limit caps the batch."""
    if only_empty:
        ids = [sid for sid in sorted(sessions) if sid in empty_ids]
    else:
        ids = [sid for sid in sorted(sessions) if sid not in stamped_ids]
    return ids[:limit] if limit else ids


def fetch_heads(host, token, session_ids) -> dict[str, str]:
    """Indexed per-session head fetch, 200 statements per pipeline."""
    heads: dict[str, str] = {}
    for i in range(0, len(session_ids), 200):
        chunk = session_ids[i : i + 200]
        results = pipeline(host, token, [(HEAD_ONE_SQL, (sid,)) for sid in chunk])
        for sid, rows in zip(chunk, results):
            heads[sid] = " ".join(r["t"] or "" for r in rows or [])[:2500]
    return heads


def run_store(
    tier: str,
    execute: bool,
    only_untagged: bool,
    limit: int | None,
    no_head: bool = False,
    only_empty: bool = False,
) -> dict:
    host = f"atlas-core-{tier}-content-{ORG_HOST}"
    token = secret(STORES[tier])
    run_id = f"tag-{datetime.now(timezone.utc):%Y%m%dT%H%M%SZ}-{uuid.uuid4().hex[:8]}"
    started = datetime.now(timezone.utc).isoformat()
    if execute:
        pipeline(host, token, DDL)
    stamped_ids: set[str] = set()
    empty_ids: set[str] = set()
    if only_untagged or only_empty:
        off = 0
        while True:
            rows = query(
                host,
                token,
                "SELECT session_id, values_json FROM enrichment_tags"
                " WHERE method=? ORDER BY session_id LIMIT 20000 OFFSET ?",
                (METHOD, off),
            )
            if not rows:
                break
            stamped_ids.update(r["session_id"] for r in rows)
            empty_ids.update(
                r["session_id"] for r in rows if empty_json(r.get("values_json"))
            )
            off += len(rows)
            if len(rows) < 20000:
                break
    sessions: dict[str, dict] = {}
    off = 0
    while True:
        rows = query(host, token, SESSIONS_SQL, (20000, off))
        if not rows:
            break
        for r in rows:
            sessions[r["id"]] = r
        off += len(rows)
        if len(rows) < 20000:
            break
    total = len(sessions)
    scanned = written = filled_topics = filled_projects = tagged = skipped = refused = 0
    tag_counts: collections.Counter = collections.Counter()
    seen: set[str] = set()

    def emit(batch: list[tuple[dict, str]]) -> None:
        nonlocal \
            scanned, \
            written, \
            filled_topics, \
            filled_projects, \
            tagged, \
            skipped, \
            refused
        stmts = []
        tag_rows = []
        now = datetime.now(timezone.utc).isoformat()
        for r, head in batch:
            if only_untagged and r["id"] in stamped_ids:
                skipped += 1
                continue
            if not sensitivity_allowed(tier, r.get("sensitivity")):
                refused += 1
                continue
            scanned += 1
            title = r.get("title") or ""
            context = " ".join(
                str(r.get(k) or "")
                for k in ("source_path", "kind", "client", "topics", "projects")
            )
            tags, scores = tag_record(title, f"{context} {head}")
            # Existing scheme-1.0 topics that are also taxonomy tags carry
            # over directly, so enrichment never loses a known label.
            try:
                existing = json.loads(r.get("topics") or "[]")
            except (TypeError, ValueError):
                existing = []
            for t in existing if isinstance(existing, list) else []:
                if t in TAXONOMY and t not in tags and len(tags) < 8:
                    tags.append(t)
                    scores[t] = max(scores.get(t, 0), 2)
            tag_counts.update(tags)
            if tags:
                tagged += 1
            tag_rows.append(
                (
                    r["id"],
                    "tags",
                    json.dumps(tags),
                    json.dumps(scores),
                    METHOD,
                    SCHEME,
                    now,
                )
            )
            if empty_json(r.get("topics")) and tags:
                filled_topics += 1
                stmts.append(
                    (
                        "UPDATE session_labels SET topics=? WHERE session_id=?"
                        " AND (topics IS NULL OR topics IN ('','[]','null'))",
                        (json.dumps(coarse_topics(tags)), r["id"]),
                    )
                )
            if empty_json(r.get("projects")):
                projs = project_hits(title, f"{context} {head}")
                if projs:
                    filled_projects += 1
                    stmts.append(
                        (
                            "UPDATE session_labels SET projects=? WHERE session_id=?"
                            " AND (projects IS NULL OR projects IN ('','[]','null'))",
                            (json.dumps(projs), r["id"]),
                        )
                    )
            written += 1
        if execute:
            # Multi-row VALUES: one statement per 500 tag rows (per-row
            # statements measured ~830 rows/min under lane contention).
            for i in range(0, len(tag_rows), 500):
                chunk = tag_rows[i : i + 500]
                sql = (
                    "INSERT OR REPLACE INTO enrichment_tags"
                    "(session_id, dimension, values_json, scores_json,"
                    " method, scheme, updated_at) VALUES "
                    + ",".join("(?,?,?,?,?,?,?)" for _ in chunk)
                )
                pipeline(host, token, [(sql, tuple(v for row in chunk for v in row))])
            for i in range(0, len(stmts), 1000):
                pipeline(host, token, stmts[i : i + 1000])

    if only_untagged or only_empty:
        targets = [
            sessions[sid]
            for sid in select_targets(
                sessions, stamped_ids, empty_ids, only_empty, limit
            )
        ]
        heads = {} if no_head else fetch_heads(host, token, [r["id"] for r in targets])
        for i in range(0, len(targets), 500):
            emit([(r, heads.get(r["id"], "")) for r in targets[i : i + 500]])
            print(
                f"[{tier}] bounded scanned={scanned} tagged={tagged} "
                f"refused_sensitive={refused}",
                flush=True,
            )
    off = 0
    while not no_head and not (only_untagged or only_empty):
        rows = query(host, token, HEAD_SQL, (20000, off))
        if not rows:
            break
        batch = []
        for r in rows:
            sess = sessions.get(r["session_id"])
            if sess is not None:
                seen.add(r["session_id"])
                batch.append((sess, r.get("head") or ""))
        emit(batch)
        off += len(rows)
        print(
            f"[{tier}] heads={off} scanned={scanned} tagged={tagged} "
            f"filled_topics={filled_topics} filled_projects={filled_projects}",
            flush=True,
        )
        if limit and scanned >= limit:
            break
        if len(rows) < 20000:
            break
    if not limit and not (only_untagged or only_empty):
        emit([(r, "") for sid, r in sessions.items() if sid not in seen])
    finished = datetime.now(timezone.utc).isoformat()
    if execute:
        pipeline(
            host,
            token,
            [
                (
                    "INSERT OR REPLACE INTO enrichment_runs VALUES (?,?,?,?,?,?,?,?)",
                    (
                        run_id,
                        METHOD,
                        started,
                        finished,
                        scanned,
                        written,
                        filled_topics,
                        filled_projects,
                    ),
                )
            ],
        )
    stamped = 0
    if execute:
        stamped = query(
            host,
            token,
            "SELECT COUNT(*) n FROM enrichment_tags WHERE method=?",
            (METHOD,),
        )[0]["n"]
    return {
        "tier": tier,
        "run_id": run_id,
        "execute": execute,
        "sessions_total": total,
        "scanned": scanned,
        "written": written,
        "skipped_already_stamped": skipped,
        "refused_sensitive": refused,
        "tagged_nonempty": tagged,
        "filled_topics": filled_topics,
        "filled_projects": filled_projects,
        "stamped_total": stamped,
        "remaining_unstamped": total - stamped if execute else None,
        "top_tags": tag_counts.most_common(20),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--execute", action="store_true", help="write (default dry-run)")
    ap.add_argument(
        "--only-untagged",
        action="store_true",
        help="skip sessions already stamped by this method",
    )
    ap.add_argument(
        "--only-empty",
        action="store_true",
        help="bounded head-text upgrade: re-tag stamped-but-empty"
        " sessions only (use with --limit)",
    )
    ap.add_argument(
        "--tier",
        action="append",
        choices=sorted(STORES),
        help="repeatable; default both tiers",
    )
    ap.add_argument("--limit", type=int, help="cap scanned per store (smoke)")
    ap.add_argument(
        "--no-head",
        action="store_true",
        help="title/context only; skip message-head scans (fast pass"
        " under store contention; full rerun upgrades tags)",
    )
    a = ap.parse_args()
    report = [
        run_store(t, a.execute, a.only_untagged, a.limit, a.no_head, a.only_empty)
        for t in (a.tier or sorted(STORES))
    ]
    print(json.dumps({"method": METHOD, "scheme": SCHEME, "stores": report}, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
