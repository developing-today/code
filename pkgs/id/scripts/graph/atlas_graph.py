"""Rank only caller-authorized collection text. Matching never creates graph edges."""

import hashlib
import importlib.util
import math
from pathlib import Path
import re
import tempfile


def _sha(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _utf8(text, message):
    try:
        return text.encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError(message) from None


def _atlas_provider():
    path = Path(__file__).resolve().parents[2] / "apps" / "atlas-notes" / "provider.py"
    spec = importlib.util.spec_from_file_location("id_atlas_notes_provider", path)
    if spec is None or spec.loader is None:
        raise ValueError("Atlas Notes provider unavailable")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _atlas_ranking(binary, texts, query):
    # Atlas Notes stores content_hash UNIQUE. Use one ephemeral session per
    # distinct text, then expand to every authorized object after ranking.
    # The provider orders source revisions before constructing sessions.
    # This projection indexes immutable text groups, not individual aliases.
    documents = [
        {"source": {"source_id": "graph-text", "revision_id": key},
         "provenance_id": key, "text": texts[key]}
        for key in sorted(texts)
    ]
    with tempfile.TemporaryDirectory() as directory:
        with _atlas_provider().running_atlas(binary, Path(directory), documents) as atlas:
            hits = atlas.search(query)
    if any(key not in texts for key in hits):
        raise ValueError("Atlas hit outside collection projection")
    return list(dict.fromkeys(hits))


def _unit_vector(values, dimension):
    if not isinstance(values, list) or len(values) != dimension:
        raise ValueError("embedding dimensions differ")
    if any(type(v) not in (float, int) or not -1e30 <= v <= 1e30 for v in values):
        raise ValueError("invalid embedding component")
    norm = math.hypot(*values)
    if not norm or norm < 1e-30:
        raise ValueError("embedding has no usable direction")
    return [v / norm for v in values]


def _semantic_ranking(vectors, query, texts):
    # A trusted local export describes a single model space. Never infer
    # compatibility from dimensions or pass text to a remote embedding service.
    if not isinstance(vectors, dict) or set(vectors) != {
        "model", "query_sha256", "query", "documents"
    }:
        raise ValueError("expected one model, query_sha256, query and documents")
    model, values, rows = vectors["model"], vectors["query"], vectors["documents"]
    if not isinstance(model, str) or not model.strip() or len(model) > 256:
        raise ValueError("missing or invalid embedding model identifier")
    _utf8(model, "missing or invalid embedding model identifier")
    if vectors["query_sha256"] != _sha(query):
        raise ValueError("embeddings belong to a different query")
    if not isinstance(values, list) or not 1 <= len(values) <= 4096:
        raise ValueError("expected 1 to 4096 dimensions")
    if not isinstance(rows, dict) or len(rows) > 10000 or len(rows) * len(values) > 4000000:
        raise ValueError("invalid or excessive embedding table")
    direction = _unit_vector(values, len(values))
    scores = {}
    for key, row in rows.items():
        if not isinstance(key, str) or not re.fullmatch("[0-9a-f]{64}", key):
            raise ValueError("expected SHA-256 of exact UTF-8 document text")
        if key not in texts:
            continue
        unit = _unit_vector(row, len(direction))
        similarity = math.fsum(x * y for x, y in zip(direction, unit))
        if similarity > 0:
            scores[key] = similarity
    return sorted(scores, key=lambda key: (-scores[key], key))


def search(documents: dict[str, str], query: str, *, binary: str | None = None,
           vectors: dict | None = None, embed=None) -> list[dict]:
    """Fuse lexical and optional local cosine ranks, then fan out equal text.

    Supply only current, readable revisions. The SHA-256 keys are temporary
    join keys for text, never replacements for the IDs in the return value.
    """
    if binary is not None and (not isinstance(binary, str) or not binary.strip()
                               or "\0" in binary):
        raise ValueError("expected a nonempty Atlas binary path")
    if binary is not None and len(_utf8(
            binary, "expected a nonempty Atlas binary path")) > 4096:
        raise ValueError("expected a nonempty Atlas binary path")
    if embed is not None and not callable(embed):
        raise ValueError("expected a callable embedding function")
    if not isinstance(query, str) or not query.strip() \
            or len(_utf8(query, "expected a nonempty query up to 4096 bytes")) > 4096:
        raise ValueError("expected a nonempty query up to 4096 bytes")
    terms = set(query.casefold().split())
    if not isinstance(documents, dict):
        raise ValueError("expected a mapping of object IDs to text")
    if len(terms) > 32 or len(documents) > 10000:
        raise ValueError("maximum 32 terms and 10000 objects")
    texts, ids = {}, {}
    size = 0
    for object_id, text in documents.items():
        if not isinstance(object_id, str) or not object_id.strip() \
                or not isinstance(text, str):
            raise ValueError("expected string object IDs and text")
        if "\0" in object_id or len(_utf8(
                object_id, "expected string object IDs and text")) > 4096:
            raise ValueError("expected string object IDs and text")
        data = _utf8(text, "expected string object IDs and text")
        size += len(data) + len(object_id.encode("utf-8"))
        if len(data) > 1024**2 or size > 32 * 1024**2:
            raise ValueError("search text exceeds 1 MiB per object or 32 MiB total")
        key = hashlib.sha256(data).hexdigest()
        texts[key] = text
        ids.setdefault(key, []).append(object_id)

    if embed is not None:
        if vectors is not None:
            raise ValueError("choose either generated or precomputed embeddings")
        if texts:
            vectors = embed(texts, query)
    semantic = [] if vectors is None else _semantic_ranking(vectors, query, texts)
    if binary is not None and texts:
        lexical = _atlas_ranking(binary, texts, query)
    else:
        scores = {}
        for key, text in texts.items():
            folded = text.casefold()
            matches = sum(term in folded for term in terms)
            if matches:
                scores[key] = matches
        lexical = sorted(scores, key=lambda key: (-scores[key], key))

    # Reciprocal rank fusion avoids comparing BM25, term counts and cosine
    # scores directly. A missing branch contributes zero.
    lex = {key: i for i, key in enumerate(lexical, 1)}
    vec = {key: i for i, key in enumerate(semantic, 1)}
    fused = {
        key: sum(1 / (60 + branch[key]) for branch in (lex, vec) if key in branch)
        for key in lex.keys() | vec.keys()
    }
    return [
        {"id": object_id, "lexical_rank": lex.get(key),
         "vector_rank": vec.get(key), "score": fused[key]}
        for key in sorted(fused, key=lambda key: (-fused[key], key))[:100]
        for object_id in sorted(ids[key])
    ]


def validate_hits(hits):
    """Check the common rank evidence shape before joining either graph view."""
    # Validate the whole atlas_graph.search shape before mutating the store,
    # so a malformed later hit cannot leave earlier ranks behind.
    if not isinstance(hits, (list, tuple)) or len(hits) > 10000:
        raise ValueError("expected a list of search hits")
    for hit in hits:
        if not isinstance(hit, dict) or set(hit) != {"id", "lexical_rank",
                                                     "vector_rank", "score"}:
            raise ValueError("malformed search hit")
        if not isinstance(hit["id"], str) or not hit["id"]:
            raise ValueError("malformed search hit id")
        for rank in (hit["lexical_rank"], hit["vector_rank"]):
            if rank is not None and (type(rank) is not int or rank < 1):
                raise ValueError("malformed search hit rank")
        score = hit["score"]
        if score is not None and (type(score) not in (int, float)
                                  or not -math.inf < score < math.inf):
            raise ValueError("malformed search hit score")
