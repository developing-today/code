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
  content-token`), fetched at runtime via `fleet secrets get`, never
  printed or stored.

Usage: entity_link_batch.py [--batch 10000] [--report-only]
Prints a JSON report: processed, links added, entities touched,
coverage and remaining eligible chunks.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import urllib.request
from collections import Counter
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
    "The", "This", "That", "These", "Those", "There", "Then", "When",
    "What", "Which", "While", "With", "Without", "After", "Before",
    "Because", "But", "And", "For", "From", "Into", "Over", "Under",
    "Each", "Every", "Both", "Either", "Neither", "One", "Two",
    "First", "Second", "Next", "Last", "New", "Same", "Other",
    "Here", "Where", "Why", "How", "All", "Any", "No", "Not",
    "If", "In", "On", "At", "By", "To", "Of", "A", "An", "It",
    "Its", "He", "She", "They", "We", "You", "I", "My", "Your",
    "His", "Her", "Their", "Our", "User", "Assistant", "System",
    "Error", "Warning", "Note", "Example", "Result", "Output",
    "Input", "True", "False", "None", "Null", "Yes",
}

RE_ISSUE = re.compile(r"(?<!#)#(\d{3,6})(?![0-9A-Za-z])")
RE_REPO = re.compile(r"\b(developing-today|dezren39)/([A-Za-z0-9_.\-]{1,60})")
RE_DOMAIN = re.compile(r"https?://([A-Za-z0-9.\-]+\.[A-Za-z]{2,})")
RE_MODEL = re.compile(
    r"\b((?:gpt|claude|gemini|llama|qwen|deepseek|mistral|bge|snowflake-arctic)"
    r"[-_][A-Za-z0-9][A-Za-z0-9.\-_]{1,40})\b", re.I)
RE_CAMEL = re.compile(r"\b([A-Z][a-z]{2,}(?:[A-Z][a-z]{2,}){1,3})\b")
# Contiguous capitalized words only: connector phrases ("Turso and
# Cloudflare Workers") are conjunctions of entities, not entities.
RE_PROPER = re.compile(r"\b([A-Z][a-z]{2,}(?:\s+[A-Z][a-z]{2,}){1,2})\b")

_dict_res = []
for canon, aliases in DICTIONARY.items():
    for alias in aliases:
        if alias.startswith("~"):
            _dict_res.append((canon, re.compile(r"\b" + re.escape(alias[1:]) + r"\b", re.I)))
        else:
            _dict_res.append((canon, re.compile(r"\b" + re.escape(alias) + r"\b")))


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
        add("repo", f"{m.group(1)}/{m.group(2).rstrip('.')}", m.group(0))
    for m in RE_ISSUE.finditer(text):
        add("issue", f"#{m.group(1)}", m.group(0))
    for m in RE_DOMAIN.finditer(text):
        add("domain", m.group(1).lower(), m.group(0))
    for m in RE_MODEL.finditer(text):
        add("model", m.group(1).lower(), m.group(0))
    for canon, rx in _dict_res:
        for m in rx.finditer(text):
            add("named", canon, m.group(0))
    for m in RE_CAMEL.finditer(text):
        if m.group(1) not in DICTIONARY:
            add("named", m.group(1), m.group(0))
    for m in RE_PROPER.finditer(text):
        phrase = m.group(1)
        first = phrase.split()[0]
        if first in STOP_START:
            continue
        if phrase in DICTIONARY:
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
        fleet = Path.home() / "tools" / "fleet"
        self.token = subprocess.check_output(
            [str(fleet), "secrets", "get", SECRET_NAME], text=True).strip()

    def pipeline(self, stmts: list[tuple[str, tuple]]) -> list[list[dict]]:
        reqs = [{"type": "execute",
                 "stmt": {"sql": s, "args": [_arg(a) for a in args]}}
                for s, args in stmts]
        reqs.append({"type": "close"})
        body = json.dumps({"requests": reqs}).encode()
        req = urllib.request.Request(
            f"https://{HOST}/v2/pipeline", data=body, method="POST",
            headers={"Authorization": f"Bearer {self.token}",
                     "Content-Type": "application/json"})
        out = json.loads(urllib.request.urlopen(req, timeout=180).read())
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

            results.append([{cols[i]: val(v) for i, v in enumerate(row)}
                            for row in result.get("rows", [])])
        return results

    def q(self, sql: str, args: tuple = ()) -> list[dict]:
        return self.pipeline([(sql, args)])[0]

    def batched(self, stmts: list[tuple[str, tuple]], size: int = 400) -> None:
        for i in range(0, len(stmts), size):
            self.pipeline(stmts[i:i + size])


def coverage(store: Store) -> dict:
    # One scan of the (large, text-bearing) chunks table; the
    # enrichment tables are small and counted separately. Full scans
    # here dominate batch wall-time, so never add another one.
    elig = ",".join(f"'{s}'" for s in ELIGIBLE)
    row = store.q(
        f"""SELECT SUM(sensitivity IN ({elig})) eligible,
                   SUM(sensitivity NOT IN ({elig})) excluded
            FROM chunks""")[0]
    total, excluded = row["eligible"] or 0, row["excluded"] or 0
    done = store.q(
        "SELECT COUNT(*) n FROM entity_link_state WHERE extractor=?", (EXTRACTOR,))[0]["n"]
    links = store.q(
        "SELECT COUNT(*) n FROM chunk_entity_links WHERE extractor=?", (EXTRACTOR,))[0]["n"]
    entities = store.q("SELECT COUNT(*) n FROM entities")[0]["n"]
    return {"eligible_chunks": total, "processed_chunks": done,
            "remaining_chunks": total - done, "links": links,
            "entities": entities, "excluded_chunks": excluded,
            "coverage_pct": round(100.0 * done / total, 3) if total else 0.0}


def run_batch(store: Store, batch: int) -> dict:
    store.batched([(d, ()) for d in DDL])
    # Cheap before-counts only (small tables); the one chunks scan
    # happens in the after-coverage below.
    before = {
        "links": store.q("SELECT COUNT(*) n FROM chunk_entity_links "
                         "WHERE extractor=?", (EXTRACTOR,))[0]["n"],
        "entities": store.q("SELECT COUNT(*) n FROM entities")[0]["n"],
    }
    elig = ",".join(f"'{s}'" for s in ELIGIBLE)
    rows: list[dict] = []
    page = 2000
    while len(rows) < batch:
        want = min(page, batch - len(rows))
        got = store.q(
            f"""SELECT c.id, c.text FROM chunks c
                LEFT JOIN entity_link_state s
                  ON s.chunk_id = c.id AND s.extractor = ?
                WHERE c.sensitivity IN ({elig}) AND s.chunk_id IS NULL
                  AND c.id > ?
                ORDER BY c.id ASC LIMIT ?""",
            (EXTRACTOR, rows[-1]["id"] if rows else 0, want))
        if not got:
            break
        rows.extend(got)
        if len(got) < want:
            break

    per_chunk: dict[int, dict] = {}
    entity_meta: dict[tuple[str, str], str] = {}
    chunk_counts: Counter = Counter()
    for r in rows:
        ents = extract(r["text"] or "")
        per_chunk[r["id"]] = ents
        for key, meta in ents.items():
            entity_meta[key] = meta["canonical"]
            chunk_counts[key] += 1

    now = datetime.now(timezone.utc).isoformat()
    store.batched([
        ("INSERT OR IGNORE INTO entities(entity_type,canonical,normalized,"
         "first_seen_at,last_seen_at) VALUES (?,?,?,?,?)",
         (etype, canon, norm, now, now))
        for (etype, norm), canon in entity_meta.items()])

    ids: dict[tuple[str, str], int] = {}
    keys = list(entity_meta)
    for i in range(0, len(keys), 300):
        part = keys[i:i + 300]
        marks = ",".join("(?,?)" for _ in part)
        args = tuple(x for k in part for x in k)
        for row in store.q(
                f"SELECT entity_id,entity_type,normalized FROM entities "
                f"WHERE (entity_type,normalized) IN ({marks})", args):
            ids[(row["entity_type"], row["normalized"])] = row["entity_id"]

    link_stmts, state_stmts = [], []
    for chunk_id, ents in per_chunk.items():
        for key, meta in ents.items():
            link_stmts.append((
                "INSERT OR IGNORE INTO chunk_entity_links"
                "(chunk_id,entity_id,surface,mentions,extractor) VALUES (?,?,?,?,?)",
                (chunk_id, ids[key], meta["surface"][:200], meta["mentions"], EXTRACTOR)))
        state_stmts.append((
            "INSERT OR IGNORE INTO entity_link_state"
            "(chunk_id,extractor,processed_at,entity_count) VALUES (?,?,?,?)",
            (chunk_id, EXTRACTOR, now, len(ents))))
    store.batched(link_stmts)
    store.batched(state_stmts)
    # Each chunk is stamped once per extractor, so incrementing by this
    # batch's distinct-chunk counts cannot double-count on rerun.
    store.batched([
        ("UPDATE entities SET mention_chunks=mention_chunks+?, last_seen_at=? "
         "WHERE entity_id=?", (chunk_counts[key], now, ids[key]))
        for key in keys])

    after = coverage(store)
    return {"extractor": EXTRACTOR, "batch_requested": batch,
            "processed_this_run": len(rows),
            "links_added": after["links"] - before["links"],
            "entities_added": after["entities"] - before["entities"],
            "entities_touched": len(entity_meta),
            "spend_usd": 0.0, "provider": "deterministic-local",
            **after}


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--batch", type=int, default=10000)
    p.add_argument("--report-only", action="store_true")
    args = p.parse_args()
    store = Store()
    if args.report_only:
        store.batched([(d, ()) for d in DDL])
        print(json.dumps({"extractor": EXTRACTOR, **coverage(store)}, indent=2))
        return 0
    print(json.dumps(run_batch(store, args.batch), indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
