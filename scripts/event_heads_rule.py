#!/usr/bin/env python3
"""Event heads rule: cap 32, author's latest always named (#22264).

IDEA-0198: an author's event announcement names at most 32 heads.
The author's own latest head is always named; when the frontier
overflows the cap, the oldest non-author heads are merged (a merge
event naming them) instead of being named individually, bounding
storm costs without dropping history.  Pure planning: given head
records, produce the named set and the overflow merge plan.
Refs #18437, #2056.
"""

from __future__ import annotations

import sys

HEADS_CAP = 32


def _validate(heads, author):
    seen = set()
    for head in heads:
        for field in ("id", "author", "seq"):
            if field not in head:
                raise ValueError(f"head missing {field}: {head!r}")
        if head["id"] in seen:
            raise ValueError(f"duplicate head id {head['id']!r}")
        seen.add(head["id"])
        if not isinstance(head["seq"], int) or head["seq"] < 0:
            raise ValueError("seq must be a non-negative int")
    if not author:
        raise ValueError("author must be non-empty")


def author_latest(heads, author):
    """The author's latest head (max seq), or None if they have none."""
    own = [h for h in heads if h["author"] == author]
    return max(own, key=lambda h: h["seq"]) if own else None


def plan_heads(heads, author, cap=HEADS_CAP):
    """Return {named: [ids], merge: [ids], author_latest: id|None}.

    Named heads are the newest `cap` heads, except the author's
    latest is always named even when it is not among the newest.
    Everything not named goes into the overflow merge plan, oldest
    first.  The named set never exceeds the cap.
    """
    if not isinstance(cap, int) or cap < 1:
        raise ValueError("cap must be a positive int")
    _validate(heads, author)
    latest = author_latest(heads, author)
    by_newest = sorted(heads, key=lambda h: (-h["seq"], h["id"]))
    named = by_newest[:cap]
    if latest is not None and latest not in named:
        # Author's latest displaces the oldest named non-author head.
        named = named[:cap - 1] + [latest] if cap > 1 else [latest]
    named_ids = {h["id"] for h in named}
    overflow = sorted((h for h in heads if h["id"] not in named_ids),
                      key=lambda h: (h["seq"], h["id"]))
    return {
        "named": [h["id"] for h in
                  sorted(named, key=lambda h: (-h["seq"], h["id"]))],
        "merge": [h["id"] for h in overflow],
        "author_latest": latest["id"] if latest else None,
        "cap": cap,
    }


def merge_event(plan, author):
    """The merge event record for an overflow plan, or None."""
    if not plan["merge"]:
        return None
    return {"kind": "heads-merge", "author": author,
            "parents": list(plan["merge"]),
            "named_after": list(plan["named"])}


def main(argv=None):
    heads = [{"id": f"h{i}", "author": "peer", "seq": i}
             for i in range(40)]
    heads.append({"id": "mine-old", "author": "me", "seq": 1})
    plan = plan_heads(heads, "me")
    print(f"named={len(plan['named'])} merge={len(plan['merge'])} "
          f"author_latest={plan['author_latest']}")
    assert len(plan["named"]) == HEADS_CAP
    assert "mine-old" in plan["named"]
    return 0


if __name__ == "__main__":
    sys.exit(main())
