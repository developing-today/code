import sys, os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from repo_pipeline import Node, effective_classifications
from search_query import *


def test_ancestor_decay_to_root():
    repo = Node(
        "r:", "repo", "", classifications=[{"label": "infra", "confidence": 1.0}]
    )
    grand = Node(
        "r:a", "dir", "a", classifications=[{"label": "auth", "confidence": 1.0}]
    )
    parent = Node(
        "r:a/b", "dir", "a/b", classifications=[{"label": "auth", "confidence": 0.5}]
    )
    f = Node("r:a/b/c.rs", "file", "a/b/c.rs")
    eff = {c["label"]: c for c in effective_classifications(f, [parent, grand, repo])}
    assert (
        eff["auth"]["confidence"] == 0.35 and eff["auth"]["distance"] == 1
    )  # nearest wins
    assert (
        eff["infra"]["confidence"] == round(0.7**3, 3) and eff["infra"]["distance"] == 3
    )


def test_query_language():
    q = parse_query(
        'label:auth++ -label:docs kind:file "exact phrase" token+++ old-- mid^2.5 +must -never'
    )
    assert q.label_boosts == [{"label": "auth", "factor": 2.0}]
    assert q.label_excludes == ["docs"] and q.kind == "file"
    t = {x["text"]: x for x in q.terms}
    assert t["exact phrase"]["phrase"] and t["token"]["factor"] == 4.0
    assert t["old"]["factor"] == 0.5 and t["mid"]["factor"] == 2.5
    assert t["must"]["required"] and t["never"]["excluded"]
    assert parse_query("label:pki").classification_only


def test_nl_preprocess():
    q = preprocess_nl("where is the login certificate handling in files")
    assert q.kind == "file"
    assert {b["label"] for b in q.label_boosts} == {"auth", "pki"}
    assert "the" not in [t["text"] for t in q.terms]


def test_rrf_and_boosts():
    scores = rrf_merge(["a", "b"], ["b", "c"])  # b in both signals wins
    assert max(scores, key=scores.get) == "b"
    docs = {
        "a": {"classifications": [{"label": "auth", "confidence": 1.0}]},
        "b": {"classifications": [{"label": "docs", "confidence": 1.0}]},
        "c": {"classifications": []},
    }
    ranked = apply_boosts(scores, docs, parse_query("x label:auth+++ -label:docs"))
    assert [d for d, _ in ranked][0] == "a" and "b" not in dict(ranked)


def test_classification_search_and_schema_expand():
    register_label("topic", "gpu")
    assert valid_label("topic", "gpu") and not valid_label("topic", "bogus")
    docs = {
        "a": {"classifications": [{"label": "gpu", "confidence": 0.9}]},
        "b": {"classifications": [{"label": "gpu", "confidence": 0.35}]},
    }
    assert classification_search(docs, parse_query("label:gpu"))[0][0] == "a"


def test_rerank_opt_in():
    ranked = [("a", 3.0), ("b", 2.0), ("c", 1.0)]
    assert rerank(ranked, {}, "q") == ranked  # off by default
    out = rerank(ranked, {}, "q", model_fn=lambda q, docs: ["c", "a", "b"])
    assert [d for d, _ in out] == ["c", "a", "b"]


def test_label_point_halved():
    from search_query import LABEL_POINT

    assert LABEL_POINT == 0.01


def test_luna_preprocess_and_fallback():
    from search_query import preprocess_nl_luna

    q = preprocess_nl_luna(
        "login stuff",
        lambda t, labels: {
            "terms": ["session"],
            "kind": "file",
            "labels": ["auth", "bogus"],
        },
    )
    assert q.kind == "file" and q.label_boosts == [{"label": "auth", "factor": 2.0}]
    q2 = preprocess_nl_luna("login files", lambda t, l: 1 / 0)
    assert q2.terms  # deterministic fallback


def test_classifier_suggestions_gated():
    from search_query import (
        classifier_prompt,
        parse_classifier_output,
        review_label_suggestions,
        SCHEMAS,
    )

    assert "auth" in classifier_prompt("x") and "suggested_labels" in classifier_prompt(
        "x"
    )
    out = parse_classifier_output(
        {
            "classifications": [
                {"dimension": "topic", "label": "auth", "confidence": 0.9},
                {"dimension": "topic", "label": "quantum", "confidence": 0.8},
            ]
        }
    )
    assert (
        len(out["classifications"]) == 1
        and out["suggested_labels"][0]["label"] == "quantum"
    )
    assert (
        review_label_suggestions(out["suggested_labels"], "policy")[0]["decision"]
        == "pending"
    )
    v = review_label_suggestions(
        out["suggested_labels"],
        "policy",
        lambda s, p, sch: [{"decision": "approve", "reason": "recurring"}],
    )
    assert v[0]["decision"] == "approve" and "quantum" in SCHEMAS["topic"]["labels"]


def test_trace_storage_and_prompt():
    from search_query import (
        record_trace,
        preprocess_traced,
        rerank_traced,
        luna_preprocess_prompt,
        preprocess_nl,
    )

    recs = []
    q = preprocess_traced(
        "login files",
        recs.append,
        embed_fn=lambda t: [0.1, 0.2],
        model_fn=lambda t, l: {"terms": ["login"], "kind": "file", "labels": ["auth"]},
    )
    assert [r["kind"] for r in recs] == ["preprocess-deterministic", "preprocess-luna"]
    assert all(r["embedding"] == [0.1, 0.2] and r["id"] for r in recs)
    # secret: plain normal sink refused (fail closed, no leak)
    assert record_trace(recs.append, "x", "a", "b", sensitivity="secret") is None
    assert all(r.get("sensitivity") != "secret" for r in recs)
    out = rerank_traced(
        [("a", 1), ("b", 2)],
        {"a": {"summary": "s"}},
        "q",
        recs.append,
        model_fn=lambda q, d: ["b", "a"],
    )
    assert recs[-1]["kind"] == "rerank-luna"
    p = luna_preprocess_prompt("login files", preprocess_nl("login files"))
    for s in (
        "Schema:",
        "Policy:",
        "great",
        "terrible",
        "Original input:",
        "Deterministic transform:",
    ):
        assert s in p


def test_secret_trace_routing():
    from search_query import TraceRouter, record_trace, filter_traces, preprocess_traced

    normal, drive, atlas = [], [], []
    router = TraceRouter(normal.append, drive.append, atlas.append)
    tid = record_trace(
        router,
        "preprocess-luna",
        "secret q",
        "secret a",
        embed_fn=lambda t: [0.3],
        sensitivity="secret",
    )
    assert tid and normal == []
    # Drive: full payload, bucket marked secret
    assert drive[0]["bucket"] == "secret"
    assert drive[0]["input"] == "secret q" and drive[0]["payload_hash"]
    # Atlas: metadata+embedding only, NO plaintext
    assert atlas[0]["bucket"] == "secret" and atlas[0]["embedding"] == [0.3]
    assert "input" not in atlas[0] and "output" not in atlas[0]
    assert atlas[0]["drive_pointer"] == tid
    # clearance pre-filter: invisible below secret, visible at secret
    assert filter_traces(atlas, "sensitive") == []
    assert filter_traces(atlas, "secret") == atlas
    # no secret sink configured -> refused, nothing stored anywhere
    bare = TraceRouter(normal.append)
    assert record_trace(bare, "x", "a", "b", sensitivity="local-only") is None
    assert normal == []
    # normal trace still routes normally through router
    assert record_trace(router, "x", "a", "b", sensitivity="internal")
    assert len(normal) == 1 and len(drive) == 1
    # traced preprocess at secret sensitivity: both traces secret-routed
    preprocess_traced(
        "login files",
        router,
        sensitivity="secret",
        model_fn=lambda t, l: {"terms": ["login"], "kind": "file", "labels": []},
    )
    assert len(drive) == 3 and len(normal) == 1
