"""Repo summarize/classify/embed pipeline core (Colab notebooks import this).

Pure logic, no GPU/network: chunking, taxonomy, privacy lattice,
classification inheritance, query filtering. Notebooks add models + I/O.
Target in repo: pkgs/ai-router/colab/repo_pipeline.py
"""

from __future__ import annotations
import hashlib, re
from dataclasses import dataclass, field

# Sensitivity ladder (house): public < internal < private < sensitive.
SENSITIVITY = {"public": 0, "internal": 1, "private": 2, "sensitive": 3}
# Colab is an external runtime: only these may leave for it, and only in a
# manually released batch. private/sensitive never go to Colab.
COLAB_ALLOWED = {"public", "internal"}

TAXONOMY = [
    "auth",
    "billing",
    "build",
    "ci",
    "cli",
    "config",
    "crypto",
    "data",
    "deploy",
    "docs",
    "frontend",
    "infra",
    "mcp",
    "networking",
    "pki",
    "queue",
    "secrets",
    "storage",
    "testing",
    "ui",
    "worker",
]

SECRET_PATH = re.compile(
    r"(^|/)(\.env|.*\.(pem|key|p12|pfx)|id_rsa.*|credentials.*|.*secret.*)$", re.I
)


def content_hash(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()


def colab_eligible(path: str, sensitivity: str) -> bool:
    return sensitivity in COLAB_ALLOWED and not SECRET_PATH.search(path)


@dataclass
class Node:
    id: str  # repo:path  (dir/file) or repo:path#part
    kind: str  # repo|dir|file|part
    path: str
    sensitivity: str = "internal"
    summary: str = ""
    classifications: list = field(default_factory=list)  # [{label,confidence,source}]
    hash: str = ""
    parent: str | None = None


def split_parts(path: str, text: str, max_chars: int = 6000) -> list[dict]:
    """Split a file into classifiable parts: md headings / code symbols,
    falling back to size windows. Small files = one part (the file)."""
    if len(text) <= max_chars:
        return [{"name": path, "text": text}]
    if path.endswith((".md", ".mdx", ".rst", ".txt")):
        chunks = re.split(r"(?m)(?=^#{1,3} )", text)
    else:
        chunks = re.split(
            r"(?m)(?=^(?:export )?(?:async )?(?:fn|func|function|class|def|impl|struct|enum) )",
            text,
        )
    parts, buf = [], ""
    for c in chunks:
        if len(buf) + len(c) > max_chars and buf:
            parts.append(buf)
            buf = c
        else:
            buf += c
        while len(buf) > max_chars:  # hard window for giant symbols
            parts.append(buf[:max_chars])
            buf = buf[max_chars:]
    if buf:
        parts.append(buf)
    return [{"name": f"{path}#part{i}", "text": p} for i, p in enumerate(parts)]


def aggregate_classifications(items: list[list[dict]], top_k: int = 5) -> list[dict]:
    """Weighted vote: part/file classifications -> parent. Confidence is
    mean confidence weighted by votes; source records provenance."""
    score: dict[str, list[float]] = {}
    for cls in items:
        for c in cls:
            if c["label"] in TAXONOMY:
                score.setdefault(c["label"], []).append(float(c["confidence"]))
    out = [
        {
            "label": k,
            "confidence": round(sum(v) / len(v) * min(1.0, len(v) / 3), 3),
            "source": "aggregate",
            "votes": len(v),
        }
        for k, v in score.items()
    ]
    return sorted(out, key=lambda c: -c["confidence"])[:top_k]


INHERIT_DECAY = 0.7  # per level: parent 0.7x, grandparent 0.49x, repo root 0.7^depth


def effective_classifications(node: Node, ancestors: list[Node]) -> list[dict]:
    """Own classifications win; ancestor classifications (parent,
    grandparent, ... repo root; pass nearest-first) inherit with
    confidence * 0.7**distance + source=inherited/from, so filters can
    include or exclude inherited labels explicitly. Nearest ancestor
    wins a label; own always beats inherited."""
    own = {
        c["label"]: dict(c, source=c.get("source", "own")) for c in node.classifications
    }
    for distance, anc in enumerate(ancestors, start=1):
        for c in anc.classifications:
            if c["label"] not in own:
                own[c["label"]] = {
                    "label": c["label"],
                    "confidence": round(c["confidence"] * INHERIT_DECAY**distance, 3),
                    "source": "inherited",
                    "from": anc.id,
                    "distance": distance,
                }
    return sorted(own.values(), key=lambda c: -c["confidence"])


def dir_sensitivity(children: list[Node]) -> str:
    """A dir summary is as sensitive as the most sensitive child it
    summarizes. (A separate lower-sensitivity summary may be generated
    from only the children at/below that level — see DESIGN.md.)"""
    if not children:
        return "public"
    return max((c.sensitivity for c in children), key=lambda s: SENSITIVITY[s])


def visible(node_sensitivity: str, clearance: str) -> bool:
    return SENSITIVITY[node_sensitivity] <= SENSITIVITY[clearance]


def query_filter(
    records: list[dict],
    clearance: str,
    mode: str = "both",
    labels: list[str] | None = None,
    include_inherited: bool = True,
) -> list[dict]:
    """Pre-filter BEFORE vector search: privacy first (never surface, rank,
    or count more-private embeds), then node kind, then labels.
    mode: file|dir|both (part records count as file)."""
    kinds = {
        "file": {"file", "part"},
        "dir": {"dir", "repo"},
        "both": {"file", "part", "dir", "repo"},
    }[mode]
    out = []
    for r in records:
        if not visible(r["sensitivity"], clearance):
            continue
        if r["node_kind"] not in kinds:
            continue
        if labels:
            have = {
                c["label"]
                for c in r["classifications"]
                if include_inherited or c.get("source") != "inherited"
            }
            if not set(labels) <= have:
                continue
        out.append(r)
    return out


def embed_records(node: Node, ancestors: list[Node]) -> list[dict]:
    """Embed targets per node: summary + classification text (+ content
    chunks are emitted by the notebook per part). Every record carries
    sensitivity + effective classifications for pre-filtering."""
    cls = effective_classifications(node, ancestors)
    base = {
        "node_id": node.id,
        "node_kind": node.kind,
        "path": node.path,
        "sensitivity": node.sensitivity,
        "classifications": cls,
        "model": "Snowflake/snowflake-arctic-embed-m-v2.0",
        "dims": 768,
    }
    recs = []
    if node.summary:
        recs.append(
            dict(
                base, kind="summary", text=node.summary, hash=content_hash(node.summary)
            )
        )
    if cls:
        text = " ".join(c["label"] for c in cls)
        recs.append(
            dict(base, kind="classification", text=text, hash=content_hash(text))
        )
    return recs
