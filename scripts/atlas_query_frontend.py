#!/usr/bin/env python3
"""Atlas query-understanding front-end core (#5773).

Pure, host-independent stages in front of retrieval, each toggleable
off / deprioritized / on: conservative spell correction
(Damerau-Levenshtein candidate generation + character-trigram
similarity against a corpus-vocabulary dictionary with term
frequencies; the original query is always retained as a variant,
never silently substituted) and dual submission of raw + rewritten
variants merged with provenance tags. Error-pastes, code
identifiers and quoted exact-match intent gate both stages off.
The planner model itself is host wiring; this core judges its
output, its cache key and the merge.
"""

from __future__ import annotations

import re

TOGGLES = {"off", "deprioritized", "on"}
_ERROR_MARKERS = (
    "traceback",
    "stack trace",
    "exception in thread",
    "panic:",
    "segfault",
    "at java.",
    'file "',
)
_IDENT_RE = re.compile(r"[/_]|::|\.[a-z]{1,5}\b|[a-z][A-Z]|\b\w+\(\)")


class QueryFrontendError(ValueError):
    pass


def damerau_levenshtein(a, b):
    """Edit distance where an adjacent transposition costs 1."""
    la, lb = len(a), len(b)
    d = [[0] * (lb + 1) for _ in range(la + 1)]
    for i in range(la + 1):
        d[i][0] = i
    for j in range(lb + 1):
        d[0][j] = j
    for i in range(1, la + 1):
        for j in range(1, lb + 1):
            cost = 0 if a[i - 1] == b[j - 1] else 1
            d[i][j] = min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + cost)
            if i > 1 and j > 1 and a[i - 1] == b[j - 2] and a[i - 2] == b[j - 1]:
                d[i][j] = min(d[i][j], d[i - 2][j - 2] + 1)
    return d[la][lb]


def _trigrams(term):
    padded = f"  {term} "
    return {padded[i : i + 3] for i in range(len(padded) - 2)}


def trigram_jaccard(a, b):
    ta, tb = _trigrams(a), _trigrams(b)
    if not ta or not tb:
        return 0.0
    return len(ta & tb) / len(ta | tb)


def query_class(query):
    """Shape gate: exact / error-paste / code queries are never
    rewritten or spell-corrected."""
    if not isinstance(query, str) or not query.strip():
        raise QueryFrontendError("query text required")
    q = query.strip()
    if (q.startswith('"') and q.endswith('"')) or "'" == q[0] == q[-1]:
        return "exact"
    low = q.lower()
    if any(marker in low for marker in _ERROR_MARKERS):
        return "error-paste"
    if _IDENT_RE.search(q):
        return "code"
    return "natural"


def _check_toggle(name, value):
    if value not in TOGGLES:
        raise QueryFrontendError(f"{name} toggle must be one of {sorted(TOGGLES)}")


def correct(query, vocab, toggle="on"):
    """Return variants: raw always first; a corrected variant only
    when every changed token has a high-confidence corpus candidate
    (distance <=1, or <=2 for long tokens; trigram >= 0.1 — short
    transposed tokens share few trigrams; candidate
    strictly more frequent than the token as typed)."""
    _check_toggle("spell", toggle)
    if toggle == "off" or query_class(query) != "natural":
        return [{"text": query, "kind": "raw"}]
    if not isinstance(vocab, dict) or not vocab:
        raise QueryFrontendError("corpus vocabulary required")
    changed, out = False, []
    for token in query.split():
        low = token.lower()
        if low in vocab and vocab[low] > 0:
            out.append(token)
            continue
        limit = 2 if len(low) >= 8 else 1
        best, best_key = None, None
        for term, freq in vocab.items():
            if abs(len(term) - len(low)) > limit:
                continue
            dist = damerau_levenshtein(low, term)
            if dist == 0 or dist > limit:
                continue
            sim = trigram_jaccard(low, term)
            if sim < 0.1 or freq <= vocab.get(low, 0):
                continue
            key = (dist, -sim, -freq, term)
            if best_key is None or key < best_key:
                best, best_key = term, key
        if best is None:
            out.append(token)
        else:
            changed = True
            out.append(best)
    variants = [{"text": query, "kind": "raw"}]
    if changed:
        variants.append(
            {
                "text": " ".join(out),
                "kind": "corrected",
                "deprioritized": toggle == "deprioritized",
            }
        )
    return variants


def rewrite_cache_key(text, model):
    """A rewrite is a pure function of (text, model): repeat queries
    skip the inference entirely."""
    if not text or not model:
        raise QueryFrontendError("text and model required for cache key")
    return f"rewrite:{model}:{text}"


def merge_variants(raw_results, rewritten_results):
    """Dual submission merge with provenance: raw-only /
    rewritten-only / both; a doc in both keeps its best score."""
    merged = {}
    order = []
    for source, results in (("raw", raw_results), ("rewritten", rewritten_results)):
        if not isinstance(results, list):
            raise QueryFrontendError("results must be a list")
        for item in results:
            if not isinstance(item, dict) or "id" not in item:
                raise QueryFrontendError("result needs an id")
            doc = item["id"]
            score = item.get("score", 0)
            if doc not in merged:
                merged[doc] = {
                    "id": doc,
                    "score": score,
                    "provenance": f"{source}-only",
                }
                order.append(doc)
            else:
                merged[doc]["score"] = max(merged[doc]["score"], score)
                if merged[doc]["provenance"] != f"{source}-only":
                    merged[doc]["provenance"] = "both"
    return [merged[doc] for doc in order]


def _self_check():
    assert damerau_levenshtein("teh", "the") == 1
    v = correct("teh atlas", {"the": 100, "atlas": 50})
    assert v[0]["kind"] == "raw" and v[1]["text"] == "the atlas"
    print("atlas_query_frontend self-check ok")


if __name__ == "__main__":
    _self_check()
