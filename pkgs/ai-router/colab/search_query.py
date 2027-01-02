"""Atlas search query layer: classification schemas, query language,
NL preprocessing, BM25+vector RRF merge, boost/derank, optional rerank.

Pure logic, no I/O. The Rust atlas-core does the same RRF merge in
production (crates/atlas-core/src/fusion.rs, rrf_k=10, equal weights
from query-parameters-v1.json); this module is the shared spec + the
query-language/NL layer in front of it.
"""

from __future__ import annotations
import re
from dataclasses import dataclass, field

# --- Classification: multiple expandable schemas, not one flat list ---
# Each dimension is a versioned registry; adding a label = registry entry
# (data), no code change. Unknown labels are dropped at ingest, preserved
# as extras at rest (atlas-core classification.rs does the same).
SCHEMAS = {
    "topic": {
        "version": 1,
        "labels": [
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
        ],
    },
    "sensitivity": {
        "version": 1,
        "labels": ["public", "internal", "private", "sensitive"],
    },
    "kind": {"version": 1, "labels": ["repo", "dir", "file", "part"]},
    "language": {"version": 1, "labels": []},  # open: filled from extensions
}


def register_label(dimension: str, label: str) -> None:
    """Expand a schema at runtime/config load; bumps nothing silently —
    caller records schema version with the classification."""
    labels = SCHEMAS.setdefault(dimension, {"version": 1, "labels": []})["labels"]
    if label not in labels:
        labels.append(label)


def valid_label(dimension: str, label: str) -> bool:
    s = SCHEMAS.get(dimension)
    return bool(s) and (label in s["labels"] or dimension == "language")


# --- Query language ---
#   term                plain term (BM25 + vector)
#   "exact phrase"      phrase
#   +term  -term        required / excluded term
#   label:auth          classification filter (include)
#   -label:docs         classification exclude
#   label:auth++        classification boost (points, not filter)
#   kind:file|dir|both  node-kind targeting
#   path:src/**         path glob filter
#   term++ term+++      boost x2 / x4   (each + doubles)
#   term-- term---      derank x0.5 / x0.25
#   term^2.5            manual factor, overrides +/- suffixes
BOOST_STEP = 2.0


@dataclass
class Query:
    terms: list = field(
        default_factory=list
    )  # [{text,factor,required,excluded,phrase}]
    label_filters: list = field(default_factory=list)  # include (hard)
    label_excludes: list = field(default_factory=list)  # hard exclude
    label_boosts: list = field(default_factory=list)  # [{label,factor}] points
    kind: str = "both"
    path_glob: str | None = None
    classification_only: bool = False  # separate classification search


_TOKEN = re.compile(r'"([^"]+)"|(\S+)')


def _factor_suffix(tok: str) -> tuple[str, float]:
    m = re.match(r"^(.*?)(?:\^([0-9]*\.?[0-9]+)|(\+{2,})|(-{2,}))$", tok)
    if not m:
        return tok, 1.0
    base, manual, plus, minus = m.groups()
    if manual:
        return base, float(manual)
    if plus:
        return base, BOOST_STEP ** (len(plus) - 1)
    return base, BOOST_STEP ** -(len(minus) - 1)


def parse_query(text: str) -> Query:
    q = Query()
    for phrase, tok in _TOKEN.findall(text):
        if phrase:
            q.terms.append(
                {
                    "text": phrase,
                    "factor": 1.0,
                    "required": True,
                    "excluded": False,
                    "phrase": True,
                }
            )
            continue
        excluded = tok.startswith("-") and len(tok) > 1 and not tok.endswith("--")
        required = tok.startswith("+") and not tok.endswith("++")
        if excluded or required:
            tok = tok[1:]
        tok, factor = _factor_suffix(tok)
        if tok.startswith("label:"):
            label = tok[6:]
            if excluded:
                q.label_excludes.append(label)
            elif factor != 1.0:
                q.label_boosts.append({"label": label, "factor": factor})
            else:
                q.label_filters.append(label)
        elif tok.startswith("kind:") and tok[5:] in ("file", "dir", "both"):
            q.kind = tok[5:]
        elif tok.startswith("path:"):
            q.path_glob = tok[5:]
        elif tok:
            q.terms.append(
                {
                    "text": tok,
                    "factor": factor,
                    "required": required,
                    "excluded": excluded,
                    "phrase": False,
                }
            )
    q.classification_only = bool((q.label_filters or q.label_boosts) and not q.terms)
    return q


# --- NL preprocessing: target files/dirs/labels before searching ---
# Deterministic rules first (free, no model); an LLM rewrite is an
# opt-in enhancement, never required. Extracts kind intent, label
# hints via synonyms, drops filler, keeps quoted/code-ish tokens exact.
_LABEL_SYNONYMS = {
    "login": "auth",
    "authentication": "auth",
    "oauth": "auth",
    "certificate": "pki",
    "certificates": "pki",
    "tls": "crypto",
    "encryption": "crypto",
    "database": "storage",
    "deploy": "deploy",
    "deployment": "deploy",
    "tests": "testing",
    "test": "testing",
    "pipeline": "ci",
    "frontend": "frontend",
    "interface": "ui",
}
_FILLER = {
    "the",
    "a",
    "an",
    "where",
    "is",
    "are",
    "how",
    "does",
    "do",
    "find",
    "show",
    "me",
    "in",
    "of",
    "for",
    "to",
    "what",
    "which",
}


def preprocess_nl(text: str) -> Query:
    """Natural language -> structured Query. Explicit query-language
    syntax in the input passes through parse_query first."""
    if re.search(r"(label:|kind:|path:|\+\+|--|\"|\^)", text):
        return parse_query(text)
    q = Query()
    words = re.findall(r"[A-Za-z0-9_./-]+", text.lower())
    if any(w in words for w in ("folder", "directory", "directories", "folders")):
        q.kind = "dir"
    elif any(w in words for w in ("file", "files", "function", "class")):
        q.kind = "file"
    for w in words:
        if w in _FILLER or w in ("folder", "directory", "file", "files"):
            continue
        if w in _LABEL_SYNONYMS:
            q.label_boosts.append({"label": _LABEL_SYNONYMS[w], "factor": 2.0})
        q.terms.append(
            {
                "text": w,
                "factor": 1.0,
                "required": False,
                "excluded": False,
                "phrase": False,
            }
        )
    return q


# --- Scoring: RRF merge, not raw highest score ---
# BM25 (FTS) and Snowflake vector scores are incomparable scales, so
# merge by rank: score = sum(weight / (rrf_k + rank)). Defaults are
# the production query-parameters-v1 values (rrf_k=10, weights 1/1),
# i.e. the eval-tested configuration is what runs; per-query weights
# and term/label factors multiply on top.
RRF_K, FTS_WEIGHT, VECTOR_WEIGHT = 10, 1.0, 1.0
LABEL_POINT = 0.02  # one classification-boost match, ~ a mid-rank RRF hit


def rrf_merge(
    fts_ranked: list,
    vector_ranked: list,
    fts_weight: float = FTS_WEIGHT,
    vector_weight: float = VECTOR_WEIGHT,
    rrf_k: int = RRF_K,
) -> dict:
    scores: dict = {}
    for ranked, weight in ((fts_ranked, fts_weight), (vector_ranked, vector_weight)):
        for i, doc_id in enumerate(ranked):
            scores[doc_id] = scores.get(doc_id, 0.0) + weight / (rrf_k + i + 1)
    return scores


def apply_boosts(scores: dict, docs: dict, query: Query) -> list:
    """Post-fusion: term factors already shaped retrieval; here label
    boosts add points, hard excludes drop, then sort. Returns
    [(doc_id, score)] descending — ranked list, not raw-score order
    of either signal alone."""
    out = []
    for doc_id, score in scores.items():
        labels = {
            c["label"]: c.get("confidence", 1.0)
            for c in docs.get(doc_id, {}).get("classifications", [])
        }
        if set(query.label_excludes) & set(labels):
            continue
        if query.label_filters and not set(query.label_filters) <= set(labels):
            continue
        for b in query.label_boosts:
            if b["label"] in labels:
                score += LABEL_POINT * b["factor"] * labels[b["label"]]
        out.append((doc_id, round(score, 6)))
    return sorted(out, key=lambda x: -x[1])


def classification_search(docs: dict, query: Query) -> list:
    """Separate classification-only search: rank purely by matched
    label confidence (own > inherited via stored confidence), no
    text/vector signal."""
    wanted = {b["label"]: b["factor"] for b in query.label_boosts}
    for label in query.label_filters:
        wanted.setdefault(label, 1.0)
    out = []
    for doc_id, doc in docs.items():
        labels = {
            c["label"]: c.get("confidence", 1.0) for c in doc.get("classifications", [])
        }
        if set(query.label_excludes) & set(labels):
            continue
        score = sum(f * labels[l] for l, f in wanted.items() if l in labels)
        if score:
            out.append((doc_id, round(score, 6)))
    return sorted(out, key=lambda x: -x[1])


# --- Optional final rerank (Luna): opt-in, off by default ---
# Cheap model reorders top-N only; never filters, never sees
# more-private docs (privacy pre-filter already applied upstream).
# Caller supplies the model call; absent = plain RRF order.
def rerank(
    ranked: list, docs: dict, query_text: str, model_fn=None, top_n: int = 20
) -> list:
    if model_fn is None or len(ranked) <= 1:
        return ranked
    head, tail = ranked[:top_n], ranked[top_n:]
    order = model_fn(
        query_text, [(d, docs.get(d, {}).get("summary", "")) for d, _ in head]
    )
    by_id = dict(head)
    reordered = [(d, by_id[d]) for d in order if d in by_id]
    reordered += [x for x in head if x[0] not in set(order)]
    return reordered + tail
