#!/usr/bin/env python3
"""#9208 typed dependencies — cycle admission angle (lane MO, 2026-12-24)."""

EDGE_TYPES = (
    "blocks",
    "blocked_by",
    "related_to",
    "parent_of",
    "child_of",
    "duplicates",
    "supersedes",
)


def validate(r):
    f = []
    if r.get("edge_type") not in EDGE_TYPES:
        f.append("unknown edge type")
    if not r.get("from_id") or not r.get("to_id"):
        f.append("missing endpoint")
    if r.get("from_id") and r.get("from_id") == r.get("to_id"):
        f.append("self-edge forbidden")
    if r.get("creates_cycle"):
        f.append("cycle-forming edge refused")
    if r.get("edge_type") in ("blocks", "blocked_by") and not r.get("hard_blocker"):
        f.append("hard blocker must be marked hard")
    if r.get("edge_type") in ("related_to", "duplicates") and r.get(
        "blocks_eligibility"
    ):
        f.append("advisory edge must not block eligibility")
    if r.get("hierarchy_as_dependency"):
        f.append("hierarchy and hard dependencies stay distinct")
    if r.get("action") == "remove" and not r.get("reason"):
        f.append("edge removal needs a reason")
    if r.get("action") == "remove" and not r.get("history_preserved"):
        f.append("resolved history must be preserved")
    if r.get("prose_only"):
        f.append("native relationships projected, not replaced with prose")
    return f


GOOD = dict(edge_type="blocks", from_id="a", to_id="b", hard_blocker=True, action="add")


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
