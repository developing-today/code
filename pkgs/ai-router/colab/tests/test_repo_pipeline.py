import sys, os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from repo_pipeline import *


def test_privacy_prefilter():
    recs = [
        {"node_kind": "file", "sensitivity": s, "classifications": []}
        for s in SENSITIVITY
    ]
    assert [r["sensitivity"] for r in query_filter(recs, "internal")] == [
        "public",
        "internal",
    ]
    assert len(query_filter(recs, "sensitive")) == 4


def test_colab_gate():
    assert colab_eligible("src/main.rs", "internal")
    assert not colab_eligible("src/main.rs", "private")
    assert not colab_eligible(".env", "public")
    assert not colab_eligible("keys/prod.pem", "public")


def test_inheritance_discounted_and_filterable():
    d = Node(
        "r:src", "dir", "src", classifications=[{"label": "auth", "confidence": 1.0}]
    )
    f = Node(
        "r:src/a.rs",
        "file",
        "src/a.rs",
        classifications=[{"label": "crypto", "confidence": 0.9}],
    )
    eff = effective_classifications(f, [d])
    inh = [c for c in eff if c["label"] == "auth"][0]
    assert inh["source"] == "inherited" and inh["confidence"] == 0.7
    rec = dict(node_kind="file", sensitivity="internal", classifications=eff)
    assert query_filter([rec], "internal", labels=["auth"])
    assert not query_filter([rec], "internal", labels=["auth"], include_inherited=False)


def test_dir_sensitivity_is_max_child():
    kids = [Node("a", "file", "a", "public"), Node("b", "file", "b", "private")]
    assert dir_sensitivity(kids) == "private"


def test_parts_and_aggregate():
    text = "# A\n" + "x" * 5000 + "\n# B\n" + "y" * 5000
    assert len(split_parts("doc.md", text)) >= 2
    assert len(split_parts("a.rs", "fn main(){}")) == 1
    agg = aggregate_classifications(
        [
            [{"label": "auth", "confidence": 0.9}],
            [
                {"label": "auth", "confidence": 0.8},
                {"label": "bogus", "confidence": 1.0},
            ],
        ]
    )
    assert agg[0]["label"] == "auth" and len(agg) == 1


def test_query_modes():
    recs = [
        {"node_kind": k, "sensitivity": "public", "classifications": []}
        for k in ("file", "part", "dir", "repo")
    ]
    assert len(query_filter(recs, "public", "file")) == 2
    assert len(query_filter(recs, "public", "dir")) == 2
    assert len(query_filter(recs, "public", "both")) == 4
