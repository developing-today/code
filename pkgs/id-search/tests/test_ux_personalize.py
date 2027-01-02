import sys, time

sys.path.insert(0, "src")
from id_search.ux import StableStack
from id_search.personalize import (
    ActivityLog,
    GlobalWeights,
    LayeredCache,
    PersonalPipeline,
)
from id_search.streaming import stream_search


def batch(n, order=None):
    ids = order or [f"id{i}" for i in range(n)]
    return [{"id": i, "score": 1.0, "provenance": ["atlas"]} for i in ids]


def test_seen_frozen_promoted_duplicated_no_jump():
    s = StableStack(promote_gap=5)
    s.merge(batch(50))
    s.mark_seen(30, 40)  # scrolled, viewing ~38
    order = ["id38"] + [f"id{i}" for i in range(50) if i != 38]  # Atlas promotes 38->1
    plan = s.merge(batch(50, order))
    assert plan["reload"] is False and isinstance(plan["anchor_offset_adjust"], int)
    ids = [i["id"] for i in plan["items"]]
    assert ids[0] == "id38" and ids.count("id38") == 2  # duplicate up-stack + frozen
    dup = plan["items"][0]
    assert dup["duplicate_of"] == "id38"
    assert any(m["kind"] == "duplicate-promote" for m in plan["moves"])


def test_unseen_animate_and_seen_never_vanish():
    s = StableStack()
    s.merge(batch(10))
    s.mark_seen(0, 3)
    plan = s.merge(batch(5, ["id9", "id8", "id7", "id6", "id5"]))
    ids = [i["id"] for i in plan["items"]]
    assert {"id0", "id1", "id2"} <= set(ids)  # seen kept despite absence
    assert ids[0] == "id9"


def test_global_cache_shared_personal_distinct():
    log, cache = ActivityLog(), LayeredCache()
    w = GlobalWeights(log)
    w.rebuild()
    log.record("alice", "app1", "click")
    log.record("alice", "app1", "playtime", value=3600)
    calls = []

    def fetch(q):
        calls.append(q)
        return [{"id": "app1", "score": 0.1}, {"id": "app2", "score": 0.1}]

    pipe = PersonalPipeline(
        user_preprocess=lambda q, u: "alice-favs" if u == "alice" else ""
    )
    a = pipe.run("games", "alice", fetch, log=log, weights=w, cache=cache)
    b = pipe.run("games", "bob", fetch, log=log, weights=w, cache=cache)
    assert a["hits"][0]["id"] == "app1"  # personal history boost
    assert "personal-history" in a["hits"][0]["provenance"]
    assert all("personal-history" not in h.get("provenance", []) for h in b["hits"])
    a2 = pipe.run("games", "alice", fetch, log=log, weights=w, cache=cache)
    assert a2["cache"] == "personal"  # reused for that user


def test_public_default_feeds_global_private_does_not():
    log = ActivityLog()
    log.record("alice", "app1", "score", value=999)  # public default
    log.record("alice", "secret-app", "click", visibility="private")
    w = GlobalWeights(log)
    w.rebuild()
    assert w.weights.get("app1", 0) > 0 and "secret-app" not in w.weights
    assert log.public()[0].kind == "score"


def test_pipeline_order_global_then_personal():
    order, log, cache = [], ActivityLog(), LayeredCache()
    w = GlobalWeights(log)
    w.rebuild()
    pipe = PersonalPipeline(
        global_preprocess=lambda q: order.append("gpre") or q,
        user_preprocess=lambda q, u: order.append("upre") or "extra",
        global_rerank=lambda h, q: order.append("grerank") or h,
        personal_rerank=lambda h, q, u: order.append("prerank") or h,
    )
    pipe.run(
        "x",
        "alice",
        lambda q: [{"id": "a", "score": 1}],
        log=log,
        weights=w,
        cache=cache,
    )
    assert order == ["gpre", "upre", "grerank", "prerank"]


def test_streaming_default_events_and_partial_failure():
    out = "".join(
        stream_search(
            [
                ("local", lambda: [1]),
                ("atlas", lambda: (_ for _ in ()).throw(RuntimeError("down"))),
                ("personal", lambda: [2]),
            ]
        )
    )
    assert "event: start" in out and "event: local" in out
    assert "event: error" in out and "event: personal" in out and "event: final" in out


import unittest


class TestUXPersonalize(unittest.TestCase):
    pass


for _n, _f in list(globals().items()):
    if _n.startswith("test_"):
        setattr(TestUXPersonalize, _n, lambda self, f=_f: f())
