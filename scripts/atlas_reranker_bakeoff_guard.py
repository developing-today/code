#!/usr/bin/env python3
"""Guard for #18142: Atlas reranker bake-off against the golden set.

The serving path today is RRF fusion over FTS5 + Arctic Embed vectors
with no reranker. BGE-Reranker-v2-m3 is the incumbent candidate, not a
settled decision: it must pass this golden-set gate alongside the other
candidates before any reranker enters the serving path. Hosted
rerankers stay out of scope unless Drew adds them.
"""

import sys

REQUIRED_CANDIDATES = {
    "bge-reranker-v2-m3",
    "qwen3-reranker",
    "jina-reranker",
    "mxbai-rerank",
    "colbert-late-interaction",
}
HOSTED = {"cohere", "voyage"}


def validate(record):
    findings = []
    arms = record.get("arms") or []
    names = {a.get("name") for a in arms}
    missing = REQUIRED_CANDIDATES - names
    if missing:
        findings.append(f"candidate arms missing: {sorted(missing)}")
    if names & HOSTED and not record.get("drew_added_hosted"):
        findings.append("hosted reranker in scope without Drew adding it")
    if not record.get("golden_set"):
        findings.append("golden set not named")
    baseline = record.get("baseline") or {}
    if baseline.get("fusion") != "rrf-fts5+vectors":
        findings.append("baseline is not the current RRF serving path")
    if baseline.get("recall_at_10") is None or baseline.get("mrr") is None:
        findings.append("baseline recall@10/MRR not recorded")
    for arm in arms:
        label = arm.get("name") or "?"
        if not arm.get("model_id") or not arm.get("revision"):
            findings.append(f"{label}: exact model id/revision not recorded")
        if arm.get("recall_at_10") is None or arm.get("mrr") is None:
            findings.append(f"{label}: recall@10/MRR not scored")
        if arm.get("p95_latency_ms") is None:
            findings.append(f"{label}: rerank p95 latency not measured")
        if label == "colbert-late-interaction" and not arm.get("index_cost_named"):
            findings.append("colbert: index/storage cost not named")
    winner = record.get("winner")
    if winner:
        win = next((a for a in arms if a.get("name") == winner), None)
        if win is None:
            findings.append("winner is not one of the scored arms")
        elif (win.get("recall_at_10") or 0) <= (baseline.get("recall_at_10") or 0):
            findings.append("winner does not beat baseline recall@10")
        if not record.get("latency_budget_ms"):
            findings.append("serving latency budget not stated for winner")
    return findings


def _arm(name, recall, mrr, p95, **kw):
    arm = {
        "name": name,
        "model_id": f"org/{name}",
        "revision": "abc123",
        "recall_at_10": recall,
        "mrr": mrr,
        "p95_latency_ms": p95,
    }
    arm.update(kw)
    return arm


def _good():
    return {
        "golden_set": "golden-311",
        "drew_added_hosted": False,
        "baseline": {"fusion": "rrf-fts5+vectors", "recall_at_10": 0.72, "mrr": 0.448},
        "arms": [
            _arm("bge-reranker-v2-m3", 0.81, 0.55, 42),
            _arm("qwen3-reranker", 0.79, 0.53, 55),
            _arm("jina-reranker", 0.77, 0.51, 38),
            _arm("mxbai-rerank", 0.76, 0.50, 35),
            _arm("colbert-late-interaction", 0.78, 0.52, 20, index_cost_named=True),
        ],
        "winner": "bge-reranker-v2-m3",
        "latency_budget_ms": 80,
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["arms"] = bad["arms"][:2]
    assert validate(bad), "missing candidate arms must be flagged"
    print("atlas_reranker_bakeoff_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
