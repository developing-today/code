"""Graph query result -> Atlas ingestion files.

Record contract (one per entity): id, title, official_desc (verbatim from
source, never rewritten), link_summary (derived: typed in/out edges, top
neighbours), details (source attributes), provenance (query + hash).
Outputs: atlas.jsonl (machine ingestion) + one .md per entity (human/LLM
reading) + manifest.json (counts, sha256 per file, deterministic order).
Deterministic: same graph+query -> byte-identical files (sorted keys/edges),
so Atlas can diff/skip unchanged records by hash."""

import hashlib, json, re
from collections import Counter, defaultdict
from pathlib import Path

REQUIRED = ("id", "title", "official_desc", "link_summary", "details", "provenance")


def _slug(doc_id):
    return re.sub(r"[^A-Za-z0-9._-]+", "_", doc_id)


def summarize_graph(graph, query="*", top_neighbors=5):
    nodes = {n["id"]: n for n in graph["nodes"]}
    out, inb = defaultdict(list), defaultdict(list)
    for e in graph.get("edges", []):
        out[e["from"]].append(e)
        inb[e["to"]].append(e)
    records = []
    for doc_id in sorted(nodes):
        n = nodes[doc_id]

        def top(edges, key):
            return [
                {
                    "id": e[key],
                    "title": nodes.get(e[key], {}).get("title", e[key]),
                    "type": e["type"],
                    "weight": e.get("weight", 1),
                }
                for e in sorted(edges, key=lambda e: (-e.get("weight", 1), e[key]))[
                    :top_neighbors
                ]
            ]

        link_summary = {
            "outbound_count": len(out[doc_id]),
            "inbound_count": len(inb[doc_id]),
            "outbound_types": dict(
                sorted(Counter(e["type"] for e in out[doc_id]).items())
            ),
            "inbound_types": dict(
                sorted(Counter(e["type"] for e in inb[doc_id]).items())
            ),
            "top_outbound": top(out[doc_id], "to"),
            "top_inbound": top(inb[doc_id], "from"),
        }
        link_summary["text"] = (
            f"{link_summary['outbound_count']} outbound / {link_summary['inbound_count']} inbound links"
            + (
                f"; mainly {', '.join(link_summary['outbound_types'])}"
                if out[doc_id]
                else ""
            )
            + (
                f"; top neighbour: {link_summary['top_outbound'][0]['title']}"
                if out[doc_id]
                else ""
            )
        )
        rec = {
            "id": doc_id,
            "title": n["title"],
            "official_desc": n.get("official_desc", ""),
            "link_summary": link_summary,
            "details": n.get("details", {}),
            "provenance": {"query": query, "source": "graph"},
        }
        rec["provenance"]["sha256"] = hashlib.sha256(
            json.dumps(rec, sort_keys=True).encode()
        ).hexdigest()
        records.append(rec)
    return records


def validate_record(rec):
    missing = [k for k in REQUIRED if k not in rec]
    if missing:
        raise ValueError(f"{rec.get('id', '?')}: missing {missing}")
    if not rec["id"] or not rec["title"]:
        raise ValueError("empty id/title")
    return True


def _md(rec):
    ls = rec["link_summary"]
    lines = [
        f"# {rec['title']}",
        "",
        f"- id: `{rec['id']}`",
        f"- official_desc: {rec['official_desc']}",
        "",
        "## Link summary",
        ls["text"],
        "",
        *[
            f"- → {x['title']} (`{x['id']}`) [{x['type']}, w={x['weight']}]"
            for x in ls["top_outbound"]
        ],
        *[
            f"- ← {x['title']} (`{x['id']}`) [{x['type']}, w={x['weight']}]"
            for x in ls["top_inbound"]
        ],
        "",
        "## Details",
        *[f"- {k}: {v}" for k, v in sorted(rec["details"].items())],
        "",
        "## Provenance",
        f"- query: `{rec['provenance']['query']}`",
        f"- sha256: `{rec['provenance']['sha256']}`",
        "",
    ]
    return "\n".join(lines)


def write_atlas_files(records, out_dir):
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    for r in records:
        validate_record(r)
    jsonl = "".join(json.dumps(r, sort_keys=True) + "\n" for r in records)
    (out / "atlas.jsonl").write_text(jsonl)
    files = {"atlas.jsonl": hashlib.sha256(jsonl.encode()).hexdigest()}
    for r in records:
        name = f"{_slug(r['id'])}.md"
        text = _md(r)
        (out / name).write_text(text)
        files[name] = hashlib.sha256(text.encode()).hexdigest()
    manifest = {"count": len(records), "files": dict(sorted(files.items()))}
    (out / "manifest.json").write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n"
    )
    return manifest
