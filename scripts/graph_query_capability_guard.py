#!/usr/bin/env python3
"""Guard core for #22047 (lane KU)."""


def audit(q):
    f = []
    if q.get("access") != "capability":
        f.append("graph query must be capability, not store login")
    if not q.get("capability"):
        f.append("missing capability")
    if q.get("sensitivity") not in {"public", "internal", "sensitive"}:
        f.append("missing sensitivity classification")
    if q.get("sensitivity") == "sensitive" and not q.get("purpose"):
        f.append("sensitive query needs purpose")
    if not q.get("bounded"):
        f.append("query must be bounded")
    if q.get("raw_store_credentials"):
        f.append("raw store credentials forbidden")
    if q.get("write") and not q.get("write_capability"):
        f.append("write needs separate capability")
    return f


def self_check():
    assert (
        audit(
            {
                "access": "capability",
                "capability": "graph.read",
                "sensitivity": "internal",
                "bounded": True,
            }
        )
        == []
    )
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("graph_query_capability_guard self-check OK")
