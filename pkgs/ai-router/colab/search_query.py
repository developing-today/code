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
    rerank: str | None = None  # "luna" opt-in final rerank
    preprocess: str | None = None  # "luna" NL rewrite (cheap vs index)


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
        elif tok.startswith("preprocess:"):
            q.preprocess = tok[11:] or None
        elif tok.startswith("rerank:"):
            q.rerank = tok[7:] or None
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
LABEL_POINT = 0.01  # halved 2027-01-02: label++ = +0.02, label+++ = +0.04
TERM_POINT = 0.01  # term++ = +0.01, term+++ = +0.03, term-- = -0.005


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
        text = (
            docs.get(doc_id, {}).get("summary", "")
            + " "
            + docs.get(doc_id, {}).get("path", "")
        ).lower()
        for t in query.terms:
            if t["factor"] != 1.0 and t["text"].lower() in text:
                score += TERM_POINT * (t["factor"] - 1.0)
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


# Luna rerank via ai-router /decision: model pinned gpt-6-luna,
# reasoning effort low (quick reorder, not analysis), provider OpenAI
# through the router pool. Token by caller, never stored here.
LUNA_MODEL, LUNA_EFFORT = "gpt-6-luna", "low"


def luna_model_fn(router_url: str, token: str):
    import json, urllib.request

    def call(query_text, docs):
        prompt = (
            "Rank these search results for the query. Reply ONLY "
            "a JSON array of ids, best first.\nQuery: "
            + query_text
            + "\n"
            + "\n".join(f"{d}: {s[:300]}" for d, s in docs)
        )
        req = urllib.request.Request(
            router_url.rstrip("/") + "/decision",
            data=json.dumps(
                {
                    "model": LUNA_MODEL,
                    "effort": LUNA_EFFORT,
                    "provider": "openai",
                    "prompt": prompt,
                }
            ).encode(),
            headers={
                "Authorization": "Bearer " + token,
                "Content-Type": "application/json",
            },
        )
        with urllib.request.urlopen(req, timeout=30) as r:
            body = json.load(r)
        text = body.get("text") or body.get("output") or ""
        return json.loads(text[text.index("[") : text.rindex("]") + 1])

    return call


# --- Luna NL preprocessing: wired in, cheap vs the index search ---
# Deterministic rules remain fallback; model_fn = router /decision
# gpt-6-luna low. Any failure falls back to rules.
def preprocess_nl_luna(text: str, model_fn=None) -> Query:
    if model_fn is None:
        return preprocess_nl(text)
    try:
        intent = model_fn(
            text, sorted({l for d in SCHEMAS.values() for l in d["labels"]})
        )
        kind = intent.get("kind")
        q = Query(
            kind=kind if kind in ("file", "dir", "both") else "both", preprocess="luna"
        )
        for t in intent.get("terms", []):
            q.terms.append(
                {
                    "text": str(t),
                    "factor": 1.0,
                    "required": False,
                    "excluded": False,
                    "phrase": False,
                }
            )
        for lab in intent.get("labels", []):
            if any(lab in d["labels"] for d in SCHEMAS.values()):
                q.label_boosts.append({"label": lab, "factor": 2.0})
        return q if q.terms or q.label_boosts else preprocess_nl(text)
    except Exception:
        return preprocess_nl(text)


def luna_preprocess_fn(router_url: str, token: str):
    import json, urllib.request

    def call(text, labels):
        prompt = (
            "Rewrite this search request as JSON {terms:[],kind:"
            "file|dir|both,labels:[]} using ONLY labels from: "
            + ",".join(labels)
            + ". Reply ONLY JSON.\n"
            + text
        )
        req = urllib.request.Request(
            router_url.rstrip("/") + "/decision",
            data=json.dumps(
                {
                    "model": LUNA_MODEL,
                    "effort": LUNA_EFFORT,
                    "provider": "openai",
                    "prompt": prompt,
                }
            ).encode(),
            headers={
                "Authorization": "Bearer " + token,
                "Content-Type": "application/json",
            },
        )
        with urllib.request.urlopen(req, timeout=30) as r:
            body = json.load(r)
        t = body.get("text") or body.get("output") or ""
        return json.loads(t[t.index("{") : t.rindex("}") + 1])

    return call


# --- Classifier: knows FULL label list, may suggest new labels ---
# Suggestions never enter enum directly: larger LLM reviews against
# LABEL_POLICY.md (versioned); only approved additions bump version.
def classifier_prompt(text: str) -> str:
    dims = "\n".join(
        f"{d} (v{v['version']}): {', '.join(v['labels'])}"
        for d, v in SCHEMAS.items()
        if v["labels"]
    )
    return (
        "Classify the content. Use ONLY these labels:\n"
        + dims
        + "\nReply ONLY JSON {classifications:[{dimension,label,"
        "confidence}],suggested_labels:[{dimension,label,rationale}]}. "
        "Suggest a new label ONLY when no existing label fits a "
        "recurring concept; suggestions are reviewed, not applied.\n" + text[:8000]
    )


def parse_classifier_output(obj: dict) -> dict:
    known, suggested = [], list(obj.get("suggested_labels", []))
    for c in obj.get("classifications", []):
        if valid_label(c.get("dimension", ""), c.get("label", "")):
            known.append(c)
        else:
            suggested.append(
                {
                    "dimension": c.get("dimension"),
                    "label": c.get("label"),
                    "rationale": "emitted by classifier",
                }
            )
    return {"classifications": known, "suggested_labels": suggested}


REVIEW_MODEL, REVIEW_EFFORT = "gpt-6-sol", "medium"  # larger than Luna


def review_label_suggestions(
    suggestions: list, policy_text: str, model_fn=None
) -> list:
    """Larger-LLM gate. model_fn(suggestions, policy, schemas) ->
    verdicts [{decision:approve|reject|merge,merge_into?,reason}].
    No model = all pending, never auto-approved."""
    if not suggestions:
        return []
    if model_fn is None:
        return [dict(s, decision="pending") for s in suggestions]
    verdicts = model_fn(suggestions, policy_text, SCHEMAS)
    out = []
    for s, v in zip(suggestions, verdicts):
        out.append(dict(s, **v))
        if v.get("decision") == "approve":
            register_label(s["dimension"], s["label"])
            SCHEMAS[s["dimension"]]["version"] += 1
    return out


# --- Trace storage: embed + store ALL preprocess/rerank I/O ---
# Every deterministic and Luna preprocess/rerank call records input,
# output, model/effort, cache status, sensitivity. Embeddings via
# caller embed_fn (Atlas Snowflake 768d pinned upstream).
#
# Secret traces (Drew 2027-01-02 11:57): stored too, but NEVER in the
# normal bucket. Chosen design = Drive + Atlas, split by payload:
#   * Drive secret folder/bucket (marked secret, access-gated):
#     full payload JSONL archive — the only place plaintext lives.
#   * Atlas secret partition (separate table/bucket, marked secret):
#     metadata + embedding + payload hash/Drive pointer ONLY, no
#     plaintext input/output. Queryable only with secret clearance;
#     clearance pre-filter runs BEFORE vector search, so secret
#     traces never surface, rank, or count below clearance.
#   * local-only: same secret route, never leaves via normal sink.
# Fail closed: secret trace with no secret sink configured is refused
# rather than leaking into the normal sink.
import hashlib, json as _json, time as _time
from dataclasses import asdict as _asdict


@dataclass
class Trace:
    kind: str  # preprocess-deterministic|preprocess-luna|rerank-luna
    input: object
    output: object
    model: str | None = None
    effort: str | None = None
    cache: str | None = None  # HIT|MISS|None (cf-aig-cache-status)
    sensitivity: str = "internal"
    embedding: list | None = None
    ts: float = field(default_factory=_time.time)

    @property
    def id(self) -> str:
        raw = _json.dumps(
            [self.kind, self.input, self.output], sort_keys=True, default=str
        )
        return hashlib.sha256(raw.encode()).hexdigest()[:32]


SECRET_SENSITIVITIES = ("secret", "local-only")
# Clearance ladder; secret/local-only sit above sensitive.
CLEARANCE = {
    "public": 0,
    "internal": 1,
    "private": 2,
    "sensitive": 3,
    "secret": 4,
    "local-only": 4,
}


def trace_visible(sensitivity: str, clearance: str) -> bool:
    """Pre-filter predicate: apply BEFORE any vector/text search."""
    return CLEARANCE.get(sensitivity, 4) <= CLEARANCE.get(clearance, 0)


def filter_traces(records: list, clearance: str) -> list:
    return [
        r for r in records if trace_visible(r.get("sensitivity", "secret"), clearance)
    ]


class TraceRouter:
    """Routes by sensitivity. Normal sink: full record. Secret:
    drive_sink(full payload, bucket='secret') + atlas_sink(metadata+
    embedding+hash, bucket='secret', NO plaintext). Either secret
    sink may be omitted, but at least one is required (fail closed)."""

    def __init__(self, sink=None, drive_secret_sink=None, atlas_secret_sink=None):
        self.sink = sink
        self.drive = drive_secret_sink
        self.atlas = atlas_secret_sink

    def __call__(self, rec):
        if rec.get("sensitivity") not in SECRET_SENSITIVITIES:
            if self.sink:
                self.sink(rec)
            return
        if not (self.drive or self.atlas):
            raise ValueError("secret trace: no secret sink configured")
        payload_hash = hashlib.sha256(
            _json.dumps(
                [rec.get("input"), rec.get("output")],
                sort_keys=True,
                default=str,
            ).encode()
        ).hexdigest()
        if self.drive:
            self.drive(dict(rec, bucket="secret", payload_hash=payload_hash))
        if self.atlas:
            meta = {k: v for k, v in rec.items() if k not in ("input", "output")}
            self.atlas(
                dict(
                    meta,
                    bucket="secret",
                    payload_hash=payload_hash,
                    drive_pointer=rec["id"],
                )
            )


def record_trace(sink, kind, inp, out, embed_fn=None, **kw):
    """Embed (input+output text) and store one trace via sink/router.
    Secret/local-only: sink must be a TraceRouter with a secret sink,
    else refused (None) — never written to a plain normal sink."""
    secret = kw.get("sensitivity") in SECRET_SENSITIVITIES
    if secret and not isinstance(sink, TraceRouter):
        return None
    emb = None
    if embed_fn is not None:
        emb = embed_fn(_json.dumps({"input": inp, "output": out}, default=str)[:8000])
    t = Trace(kind=kind, input=inp, output=out, embedding=emb, **kw)
    try:
        sink(dict(_asdict(t), id=t.id))
    except ValueError:
        return None
    return t.id


class JsonlTraceSink:
    def __init__(self, path):
        self.path = path

    def __call__(self, rec):
        with open(self.path, "a") as f:
            f.write(_json.dumps(rec, default=str) + "\n")


def preprocess_traced(text, sink, embed_fn=None, model_fn=None, sensitivity="internal"):
    """Deterministic always recorded; Luna recorded too when used.
    sensitivity='secret' routes both traces to the secret bucket."""
    det = preprocess_nl(text)
    record_trace(
        sink,
        "preprocess-deterministic",
        text,
        _asdict(det),
        embed_fn,
        sensitivity=sensitivity,
    )
    if model_fn is None:
        return det
    q = preprocess_nl_luna(text, model_fn)
    record_trace(
        sink,
        "preprocess-luna",
        {"original": text, "deterministic": _asdict(det)},
        _asdict(q),
        embed_fn,
        sensitivity=sensitivity,
        model=LUNA_MODEL,
        effort=LUNA_EFFORT,
    )
    return q


def rerank_traced(
    ranked,
    docs,
    query_text,
    sink,
    embed_fn=None,
    model_fn=None,
    top_n=20,
    sensitivity="internal",
):
    out = rerank(ranked, docs, query_text, model_fn, top_n)
    if model_fn is not None:
        record_trace(
            sink,
            "rerank-luna",
            {
                "query": query_text,
                "candidates": [
                    (d, docs.get(d, {}).get("summary", "")) for d, _ in ranked[:top_n]
                ],
            },
            [d for d, _ in out[:top_n]],
            embed_fn,
            sensitivity=sensitivity,
            model=LUNA_MODEL,
            effort=LUNA_EFFORT,
        )
    return out


# --- Luna preprocess prompt: schema + policy + graded examples ---
# Static prefix (schema/policy/examples) first = prompt-cache friendly
# (OpenAI cached input ~10x cheaper; CF AI Gateway exact-match cache
# on top). Variable tail: original input + deterministic transform,
# so Luna corrects/augments rules instead of starting cold.
PREPROCESS_POLICY = """Rules: terms are search words, keep code identifiers exact;
labels ONLY from schema, boost not filter; kind file|dir|both from intent;
never invent labels; drop filler; preserve quoted phrases and +/- boosts."""

PREPROCESS_EXAMPLES = [
    # (grade, input, deterministic, output)
    (
        "great",
        "where is login certificate handling in files",
        {
            "terms": ["login", "certificate", "handling"],
            "kind": "file",
            "labels": ["auth", "pki"],
        },
        {
            "terms": ["login", "certificate", "handling"],
            "kind": "file",
            "labels": ["auth", "pki"],
        },
    ),
    (
        "good",
        "deployment pipeline config",
        {
            "terms": ["deployment", "pipeline", "config"],
            "kind": "both",
            "labels": ["deploy", "ci"],
        },
        {
            "terms": ["deployment", "pipeline", "config"],
            "kind": "both",
            "labels": ["deploy", "ci", "config"],
        },
    ),
    (
        "bad",
        "how does auth work",
        {"terms": ["auth", "work"], "kind": "both", "labels": ["auth"]},
        {
            "terms": ["authentication", "session", "token", "oauth"],
            "kind": "both",
            "labels": ["auth"],
        },
    ),  # bad: invented expansion terms
    (
        "terrible",
        "find secrets handling",
        {"terms": ["secrets", "handling"], "kind": "both", "labels": []},
        {
            "terms": ["secrets"],
            "kind": "both",
            "labels": ["secrets"],
            "filters": ["public"],
        },
    ),  # terrible: invented filter, dropped term
]


def luna_preprocess_prompt(text: str, deterministic: Query) -> str:
    dims = "\n".join(
        f"{d} (v{v['version']}): {', '.join(v['labels'])}"
        for d, v in SCHEMAS.items()
        if v["labels"]
    )
    ex = "\n".join(
        f"[{g}] input={i!r} deterministic={_json.dumps(d)} output={_json.dumps(o)}"
        for g, i, d, o in PREPROCESS_EXAMPLES
    )
    return (
        "Rewrite a search request as JSON {terms:[],kind:file|dir|both,"
        "labels:[]}. Reply ONLY JSON.\nSchema:\n"
        + dims
        + "\nPolicy:\n"
        + PREPROCESS_POLICY
        + "\nExamples (great/good = imitate, bad/terrible = avoid):\n"
        + ex
        + "\nOriginal input: "
        + text
        + "\nDeterministic transform: "
        + _json.dumps(_asdict(deterministic), default=str)
    )
