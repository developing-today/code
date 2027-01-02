#!/usr/bin/env python3
"""Atlas batch entity extraction/linking (#37138, lane 6).

After-the-fact, deterministic (zero hosted-model spend, no GCP, no
Workers AI neurons): extract entity mentions from Atlas chunks and
write canonical entity links back into the internal content store
(atlas-core-internal-content on Turso), beside the chunks themselves.

Hard rules enforced here:
- Only `personal`/`internal`/`public` sensitivity chunks are processed.
  `local-only`/`secret*`/`sensitive` chunks are never read for
  extraction, and the secret content store is never opened.
- Idempotent/resumable: `entity_link_state` stamps every processed
  chunk with the extractor version; reruns select only unstamped
  chunks, oldest first, so a constant loop just keeps calling this.
- Links are INSERT OR IGNORE on (chunk, entity, extractor); entity
  identity is (type, normalized name), so surface variants link to one
  canonical entity row.
- Secret is referenced by name only (`turso.atlas-core-internal-
  content-token`): hosted runs receive it as ATLAS_TURSO_TOKEN via
  the Actions OIDC secrets-door grant (atlas-entity-linking.yml,
  every 6h); local runs fall back to `fleet secrets get`. Never
  printed or stored.
- Cycle-6 quality tightening (2027-01-02) applies to newly
  processed chunks only and deliberately keeps EXTRACTOR=v1:
  bumping the stamp would reset measured coverage to 0 and force a
  full-corpus re-extract; existing links are never deleted, so the
  corpus converges as new content arrives. Tightenings: 6-digit
  hex colours are not issues, repo `.git`/domain `www.` variants
  canonicalise, proper phrases containing a stopword anywhere or
  made only of dictionary names (conjunction lists) or a dictionary
  name plus a generic tail (Sessions/Report/Loop/...) are junk, not
  entities.
- Fetch starts after the newest stamped chunk id: batches run
  oldest-first, so stamped eligible chunks form an id prefix and a
  caught-up loop must not re-page the whole corpus text every run.
  A chunk reclassified into eligibility below that cursor is the
  known miss; census `remaining_chunks` > 0 with `scanned` == 0 is
  the signal to dispatch `--full-rescan`.

Usage: entity_link_batch.py [--batch 10000] [--report-only]
       [--full-rescan]
Prints a JSON report: scanned, entities found, linked, new
entities, remaining, coverage.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

EXTRACTOR = "entity-link-v1"
HOST = "atlas-core-internal-content-dezren39.aws-us-east-1.turso.io"
SECRET_NAME = "turso.atlas-core-internal-content-token"
ELIGIBLE = ("personal", "internal", "public")
MAX_ENTITIES_PER_CHUNK = 40

DDL = [
    """CREATE TABLE IF NOT EXISTS entities(
         entity_id INTEGER PRIMARY KEY,
         entity_type TEXT NOT NULL,
         canonical TEXT NOT NULL,
         normalized TEXT NOT NULL,
         mention_chunks INTEGER NOT NULL DEFAULT 0,
         first_seen_at TEXT, last_seen_at TEXT,
         UNIQUE(entity_type, normalized))""",
    """CREATE TABLE IF NOT EXISTS chunk_entity_links(
         chunk_id INTEGER NOT NULL,
         entity_id INTEGER NOT NULL,
         surface TEXT NOT NULL,
         mentions INTEGER NOT NULL DEFAULT 1,
         extractor TEXT NOT NULL,
         PRIMARY KEY(chunk_id, entity_id, extractor))""",
    "CREATE INDEX IF NOT EXISTS idx_cel_entity ON chunk_entity_links(entity_id)",
    """CREATE TABLE IF NOT EXISTS entity_link_state(
         chunk_id INTEGER NOT NULL,
         extractor TEXT NOT NULL,
         processed_at TEXT NOT NULL,
         entity_count INTEGER NOT NULL DEFAULT 0,
         PRIMARY KEY(chunk_id, extractor))""",
]

# Known-name dictionary: canonical -> aliases (case-sensitive surfaces
# unless the alias is distinctive enough to match case-insensitively,
# marked with a leading ~).
DICTIONARY: dict[str, list[str]] = {
    "GitHub": ["GitHub", "~github.com"],
    "GitHub Actions": ["GitHub Actions"],
    "Google Cloud": ["Google Cloud"],
    "Cloudflare Pages": ["Cloudflare Pages"],
    "Neovim": ["Neovim"],
    "Wispr Flow": ["Wispr Flow"],
    "Cloudflare": ["Cloudflare"],
    "Workers AI": ["Workers AI"],
    "Cloudflare Workers": ["Cloudflare Workers"],
    "Turso": ["Turso"],
    "NixOS": ["NixOS"],
    "Nix": ["Nix"],
    "Rust": ["Rust"],
    "Python": ["Python"],
    "TypeScript": ["TypeScript"],
    "JavaScript": ["JavaScript"],
    "PostgreSQL": ["PostgreSQL", "Postgres"],
    "SQLite": ["SQLite"],
    "Docker": ["Docker"],
    "Kubernetes": ["Kubernetes"],
    "OpenCode": ["OpenCode"],
    "OpenChamber": ["OpenChamber"],
    "Claude": ["Claude"],
    "Anthropic": ["Anthropic"],
    "Gemini": ["Gemini"],
    "OpenAI": ["OpenAI"],
    "Google": ["Google"],
    "Meta": ["Meta"],
    "Slack": ["Slack"],
    "Discord": ["Discord"],
    "Tailscale": ["Tailscale"],
    "Iroh": ["Iroh"],
    "Godot": ["Godot"],
    "Launchpad": ["Launchpad"],
    "Atlas": ["Atlas"],
    "Bitwarden": ["Bitwarden"],
    "1Password": ["1Password"],
    "Desktop Commander": ["Desktop Commander"],
    "Android": ["Android"],
    "Linux": ["Linux"],
    "Wrangler": ["Wrangler"],
    "Modal": ["Modal"],
    "DeepSeek": ["DeepSeek"],
    "Snowflake": ["Snowflake"],
    "libSQL": ["libSQL"],
    "Roc": ["Roc"],
    "Zettelkasten": ["Zettelkasten"],
    "Emanote": ["Emanote"],
    "Cozystack": ["Cozystack"],
    "Ceph": ["Ceph"],
    "LINSTOR": ["LINSTOR"],
    "CloudNativePG": ["CloudNativePG"],
    "Fidelity": ["Fidelity"],
    "Osseo": ["Osseo"],
    "Menomonie": ["Menomonie"],
    "Joyce": ["Joyce"],
    "Ronnie": ["Ronnie"],
    "Oliver": ["Oliver"],
}

STOP_START = {
    "The",
    "This",
    "That",
    "These",
    "Those",
    "There",
    "Then",
    "When",
    "What",
    "Which",
    "While",
    "With",
    "Without",
    "After",
    "Before",
    "Because",
    "But",
    "And",
    "For",
    "From",
    "Into",
    "Over",
    "Under",
    "Each",
    "Every",
    "Both",
    "Either",
    "Neither",
    "One",
    "Two",
    "First",
    "Second",
    "Next",
    "Last",
    "New",
    "Same",
    "Other",
    "Here",
    "Where",
    "Why",
    "How",
    "All",
    "Any",
    "No",
    "Not",
    "If",
    "In",
    "On",
    "At",
    "By",
    "To",
    "Of",
    "A",
    "An",
    "It",
    "Its",
    "He",
    "She",
    "They",
    "We",
    "You",
    "I",
    "My",
    "Your",
    "His",
    "Her",
    "Their",
    "Our",
    "User",
    "Assistant",
    "System",
    "Error",
    "Warning",
    "Note",
    "Example",
    "Result",
    "Output",
    "Input",
    "True",
    "False",
    "None",
    "Null",
    "Yes",
}

GENERIC_TAIL = {
    "Session",
    "Sessions",
    "Daily",
    "Weekly",
    "Update",
    "Updates",
    "Report",
    "Reports",
    "Note",
    "Notes",
    "Work",
    "Run",
    "Runs",
    "Loop",
    "Batch",
    "Cycle",
    "Lane",
    "Task",
    "Tasks",
    "Issue",
    "Issues",
    "Request",
    "Requests",
    "Check",
    "Checks",
    "Status",
    "Summary",
    "Review",
    "Plan",
    "Design",
    "Test",
    "Tests",
    "Workflow",
    "Workflows",
    "Pipeline",
    "Pipelines",
}

# No leading zero, max 5 digits: #000000/#123456 are hex colours,
# not issues (corpus issue refs are <=5 digits).
RE_ISSUE = re.compile(r"(?<!#)#([1-9]\d{2,4})(?![0-9A-Za-z])")
RE_REPO = re.compile(r"\b(developing-today|dezren39)/([A-Za-z0-9_.\-]{1,60})")
RE_DOMAIN = re.compile(r"https?://([A-Za-z0-9.\-]+\.[A-Za-z]{2,})")
RE_MODEL = re.compile(
    r"\b((?:gpt|claude|gemini|llama|qwen|deepseek|mistral|bge|snowflake-arctic)"
    r"[-_][A-Za-z0-9][A-Za-z0-9.\-_]{1,40})\b",
    re.I,
)
RE_CAMEL = re.compile(r"\b([A-Z][a-z]{2,}(?:[A-Z][a-z]{2,}){1,3})\b")
# Contiguous capitalized words only: connector phrases ("Turso and
# Cloudflare Workers") are conjunctions of entities, not entities.
RE_PROPER = re.compile(r"\b([A-Z][a-z]{2,}(?:\s+[A-Z][a-z]{2,}){1,2})\b")

_dict_res = []
for canon, aliases in DICTIONARY.items():
    for alias in aliases:
        if alias.startswith("~"):
            _dict_res.append(
                (
                    canon,
                    re.compile(r"\b" + re.escape(alias[1:]) + r"\b", re.I),
                    alias[1:].lower(),
                )
            )
        else:
            _dict_res.append(
                (canon, re.compile(r"\b" + re.escape(alias) + r"\b"), alias.lower())
            )


def normalize(name: str) -> str:
    return re.sub(r"\s+", " ", name.strip().lower())


def extract(text: str) -> dict[tuple[str, str], dict]:
    """Return {(type, normalized): {canonical, surface, mentions}}."""
    found: dict[tuple[str, str], dict] = {}

    def add(etype: str, canonical: str, surface: str) -> None:
        key = (etype, normalize(canonical))
        if key in found:
            found[key]["mentions"] += 1
        else:
            found[key] = {"canonical": canonical, "surface": surface, "mentions": 1}

    for m in RE_REPO.finditer(text):
        add(
            "repo",
            f"{m.group(1)}/{m.group(2).rstrip('.').removesuffix('.git')}",
            m.group(0),
        )
    for m in RE_ISSUE.finditer(text):
        add("issue", f"#{m.group(1)}", m.group(0))
    for m in RE_DOMAIN.finditer(text):
        add("domain", m.group(1).lower().removeprefix("www."), m.group(0))
    for m in RE_MODEL.finditer(text):
        add("model", m.group(1).lower(), m.group(0))
    lowered = text.lower()
    for canon, rx, needle in _dict_res:
        if needle not in lowered:
            continue
        for m in rx.finditer(text):
            add("named", canon, m.group(0))
    for m in RE_CAMEL.finditer(text):
        if m.group(1) not in DICTIONARY:
            add("named", m.group(1), m.group(0))
    for m in RE_PROPER.finditer(text):
        phrase = m.group(1)
        words = phrase.split()
        if any(w in STOP_START for w in words):
            continue
        if phrase in DICTIONARY:
            continue
        # Conjunction/list of known names ("GitHub Cloudflare") and
        # known-name + generic tail ("OpenCode Sessions") are junk;
        # the dictionary entity itself is already linked above.
        if all(w in DICTIONARY for w in words):
            continue
        if words[-1] in GENERIC_TAIL and " ".join(words[:-1]) in DICTIONARY:
            continue
        add("named", phrase, phrase)

    if len(found) > MAX_ENTITIES_PER_CHUNK:
        keep = sorted(found.items(), key=lambda kv: -kv[1]["mentions"])
        found = dict(keep[:MAX_ENTITIES_PER_CHUNK])
    return found


# ------------------------------------------------------------------ turso
def _arg(x):
    if x is None:
        return {"type": "null"}
    if isinstance(x, int):
        return {"type": "integer", "value": str(x)}
    return {"type": "text", "value": str(x)}


class Store:
    def __init__(self) -> None:
        # Hosted loop: token injected by the workflow's OIDC grant.
        # Local: broker-first fleet secrets route, by name only.
        self.token = os.environ.get("ATLAS_TURSO_TOKEN", "").strip()
        if not self.token:
            fleet = Path.home() / "tools" / "fleet"
            self.token = subprocess.check_output(
                [str(fleet), "secrets", "get", SECRET_NAME], text=True
            ).strip()

    def pipeline(
        self, stmts: list[tuple[str, tuple]], timeout: int = 120
    ) -> list[list[dict]]:
        reqs = [
            {"type": "execute", "stmt": {"sql": s, "args": [_arg(a) for a in args]}}
            for s, args in stmts
        ]
        reqs.append({"type": "close"})
        body = json.dumps({"requests": reqs}).encode()
        req = urllib.request.Request(
            f"https://{HOST}/v2/pipeline",
            data=body,
            method="POST",
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
        )
        # Every statement this tool sends is idempotent (INSERT OR
        # IGNORE / derived recompute / reads), so a timed-out pipeline
        # is safe to retry whole. Observed 2027-01-02: DDL re-execution
        # and contended writes can stall past 180s while reads answer
        # in <1s; backoff, don't hammer.
        last = None
        for attempt in range(4):
            try:
                out = json.loads(urllib.request.urlopen(req, timeout=timeout).read())
                break
            except Exception as exc:  # timeout / transient 5xx
                last = exc
                if attempt == 3:
                    raise
                time.sleep(15 * (attempt + 1))
        else:  # pragma: no cover
            raise last
        results = []
        for res in out.get("results", []):
            if res.get("type") == "error":
                raise RuntimeError(f"SQL error: {res['error'].get('message')}")
            result = res.get("response", {}).get("result")
            if result is None:
                results.append([])
                continue
            cols = [c["name"] for c in result.get("cols", [])]

            def val(v):
                if v["type"] == "null":
                    return None
                if v["type"] == "integer":
                    return int(v["value"])
                if v["type"] == "float":
                    return float(v["value"])
                return v.get("value")

            results.append(
                [
                    {cols[i]: val(v) for i, v in enumerate(row)}
                    for row in result.get("rows", [])
                ]
            )
        return results

    def q(self, sql: str, args: tuple = ()) -> list[dict]:
        return self.pipeline([(sql, args)])[0]

    def batched(self, stmts: list[tuple[str, tuple]], size: int = 50) -> None:
        for i in range(0, len(stmts), size):
            self.pipeline(stmts[i : i + size])

    @staticmethod
    def bulk_stmts(
        prefix: str, rows: list[tuple], width: int, per_stmt: int = 500
    ) -> list[tuple[str, tuple]]:
        """Multi-row VALUES insert statements (not executed)."""
        stmts = []
        for i in range(0, len(rows), per_stmt):
            part = rows[i : i + per_stmt]
            marks = ",".join("(" + ",".join("?" * width) + ")" for _ in part)
            stmts.append(
                (f"{prefix} VALUES {marks}", tuple(x for row in part for x in row))
            )
        return stmts

    def txn(self, stmts: list[tuple[str, tuple]]) -> None:
        """Execute all statements in ONE explicit transaction.

        Measured 2027-01-02 on atlas-core-internal-content: reads
        answer in <1s but a write transaction costs ~20-80s of MVCC
        commit latency almost regardless of size (concurrent ingest
        writers contend). Per-statement/per-pipeline autocommit is
        therefore unusable; the viable unit is few, huge transactions
        with a long timeout. All statements are idempotent, so the
        pipeline retry above may replay a whole transaction safely."""
        if not stmts:
            return
        self.pipeline([("BEGIN", ())] + stmts + [("COMMIT", ())], timeout=600)


def ensure_schema(store: Store) -> None:
    """Create tables only when missing. Re-running CREATE ... IF NOT
    EXISTS DDL against this MVCC store stalls for minutes (observed
    2027-01-02) even though the objects exist; a sqlite_master read
    answers in <1s, so check first and skip DDL entirely when present."""
    have = {
        r["name"]
        for r in store.q(
            "SELECT name FROM sqlite_master WHERE name IN "
            "('entities','chunk_entity_links','entity_link_state','idx_cel_entity')"
        )
    }
    if len(have) == 4:
        return
    for stmt in DDL:
        store.q(stmt)


def coverage(store: Store) -> dict:
    # One scan of the (large, text-bearing) chunks table; the
    # enrichment tables are small and counted separately. Full scans
    # here dominate batch wall-time, so never add another one.
    elig = ",".join(f"'{s}'" for s in ELIGIBLE)
    row = store.q(
        f"""SELECT SUM(sensitivity IN ({elig})) eligible,
                   SUM(sensitivity NOT IN ({elig})) excluded
            FROM chunks"""
    )[0]
    total, excluded = row["eligible"] or 0, row["excluded"] or 0
    done = store.q(
        "SELECT COUNT(*) n FROM entity_link_state WHERE extractor=?", (EXTRACTOR,)
    )[0]["n"]
    links = store.q(
        "SELECT COUNT(*) n FROM chunk_entity_links WHERE extractor=?", (EXTRACTOR,)
    )[0]["n"]
    entities = store.q("SELECT COUNT(*) n FROM entities")[0]["n"]
    return {
        "eligible_chunks": total,
        "processed_chunks": done,
        "remaining_chunks": total - done,
        "links": links,
        "entities": entities,
        "excluded_chunks": excluded,
        "coverage_pct": round(100.0 * done / total, 3) if total else 0.0,
    }


def run_batch(store: Store, batch: int, full_rescan: bool = False) -> dict:
    ensure_schema(store)
    # Cheap before-counts only (small tables); the one chunks scan
    # happens in the after-coverage below.
    before = {
        "links": store.q(
            "SELECT COUNT(*) n FROM chunk_entity_links WHERE extractor=?", (EXTRACTOR,)
        )[0]["n"],
        "entities": store.q("SELECT COUNT(*) n FROM entities")[0]["n"],
    }
    elig = ",".join(f"'{s}'" for s in ELIGIBLE)
    # Fetch by id cursor and filter stamped ids in Python. The
    # anti-join form degrades badly on this store as state grows
    # (measured 2027-01-02: a 50k batch spent >16min fetching, no
    # writes); a plain id-ordered scan answers in ~1s per page.
    done_ids = {
        r["chunk_id"]
        for r in store.q(
            "SELECT chunk_id FROM entity_link_state WHERE extractor=?", (EXTRACTOR,)
        )
    }
    rows: list[dict] = []
    # Oldest-first batches stamp an eligible-id prefix; start after
    # it (see module docstring for the reclassification caveat).
    cursor = 0 if full_rescan or not done_ids else max(done_ids)
    cursor_start = cursor
    while len(rows) < batch:
        got = store.q(
            f"""SELECT id, text FROM chunks
                WHERE sensitivity IN ({elig}) AND id > ?
                ORDER BY id ASC LIMIT 5000""",
            (cursor,),
        )
        if not got:
            break
        cursor = got[-1]["id"]
        rows.extend(r for r in got if r["id"] not in done_ids)
        if len(got) < 5000:
            break
    rows = rows[:batch]

    per_chunk: dict[int, dict] = {}
    entity_meta: dict[tuple[str, str], str] = {}
    for r in rows:
        ents = extract(r["text"] or "")
        per_chunk[r["id"]] = ents
        for key, meta in ents.items():
            entity_meta[key] = meta["canonical"]

    now = datetime.now(timezone.utc).isoformat()
    store.txn(
        store.bulk_stmts(
            "INSERT OR IGNORE INTO entities(entity_type,canonical,normalized,"
            "first_seen_at,last_seen_at)",
            [
                (etype, canon, norm, now, now)
                for (etype, norm), canon in entity_meta.items()
            ],
            width=5,
        )
    )

    ids: dict[tuple[str, str], int] = {}
    keys = list(entity_meta)
    for i in range(0, len(keys), 300):
        part = keys[i : i + 300]
        marks = ",".join("(?,?)" for _ in part)
        args = tuple(x for k in part for x in k)
        for row in store.q(
            f"SELECT entity_id,entity_type,normalized FROM entities "
            f"WHERE (entity_type,normalized) IN ({marks})",
            args,
        ):
            ids[(row["entity_type"], row["normalized"])] = row["entity_id"]

    link_rows, state_rows = [], []
    for chunk_id, ents in per_chunk.items():
        for key, meta in ents.items():
            link_rows.append(
                (chunk_id, ids[key], meta["surface"][:200], meta["mentions"], EXTRACTOR)
            )
        state_rows.append((chunk_id, EXTRACTOR, now, len(ents)))
    # mention_chunks is derived from the links table (indexed by
    # entity), recomputed for touched entities inside the same
    # transaction: exact after any partial/killed run, never
    # double-counted on rerun.
    write_stmts = store.bulk_stmts(
        "INSERT OR IGNORE INTO chunk_entity_links"
        "(chunk_id,entity_id,surface,mentions,extractor)",
        link_rows,
        width=5,
    )
    write_stmts += store.bulk_stmts(
        "INSERT OR IGNORE INTO entity_link_state"
        "(chunk_id,extractor,processed_at,entity_count)",
        state_rows,
        width=4,
    )
    touched = [ids[k] for k in keys]
    for i in range(0, len(touched), 300):
        part = touched[i : i + 300]
        marks = ",".join("?" * len(part))
        write_stmts.append(
            (
                f"""UPDATE entities SET last_seen_at=?,
                  mention_chunks=(SELECT COUNT(*) FROM chunk_entity_links
                                  WHERE entity_id=entities.entity_id)
                WHERE entity_id IN ({marks})""",
                (now, *part),
            )
        )
    store.txn(write_stmts)

    after = coverage(store)
    return {
        "extractor": EXTRACTOR,
        "batch_requested": batch,
        "cursor_start": cursor_start,
        "full_rescan": full_rescan,
        "scanned": len(rows),
        "processed_this_run": len(rows),
        "entities_found": len(entity_meta),
        "entities_touched": len(entity_meta),
        "linked": after["links"] - before["links"],
        "links_added": after["links"] - before["links"],
        "new_entities": after["entities"] - before["entities"],
        "entities_added": after["entities"] - before["entities"],
        "remaining": after["remaining_chunks"],
        "spend_usd": 0.0,
        "provider": "deterministic-local",
        **after,
    }


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--batch", type=int, default=10000)
    p.add_argument("--report-only", action="store_true")
    p.add_argument(
        "--full-rescan",
        action="store_true",
        help="scan from id 0 (reclassified-chunk repair)",
    )
    args = p.parse_args()
    if args.batch <= 0:
        p.error("--batch must be positive")
    store = Store()
    if args.report_only:
        ensure_schema(store)
        cov = coverage(store)
        print(
            json.dumps(
                {"extractor": EXTRACTOR, "remaining": cov["remaining_chunks"], **cov},
                indent=2,
            )
        )
        return 0
    print(json.dumps(run_batch(store, args.batch, args.full_rescan), indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
