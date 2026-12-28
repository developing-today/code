#!/usr/bin/env python3
"""Guard (#21455): hidden-information reveal journal and audit discipline."""


def validate(r):
    f = []
    if not (r.get("commit_before_reveal") is True):
        f.append("commitment must precede reveal")
    if not (r.get("journal_append_only") is True):
        f.append("reveal journal must be append-only")
    if not (r.get("projection_leak_scanned") is True):
        f.append("per-viewer projections must be leak-scanned")
    if not (r.get("shuffle_seed_host_gated") is True):
        f.append("shuffle seed must stay host-gated until reveal")
    if not (
        isinstance(r.get("seats"), int)
        and isinstance(r.get("seat_range"), (list, tuple))
        and len(r["seat_range"]) == 2
        and r["seat_range"][0] <= r["seats"] <= r["seat_range"][1]
    ):
        f.append("seat count must be within declared range")
    if not (r.get("reveal_complete") is True):
        f.append("post-hand reveal must cover every hidden card")
    if not (r.get("shuffle_required") is False):
        f.append("verifiable shuffle must be optional, not required")
    if not (r.get("labels_leak_hidden") is False):
        f.append("deduction labels must not leak hidden state")
    return f


GOOD = {
    "commit_before_reveal": True,
    "journal_append_only": True,
    "projection_leak_scanned": True,
    "shuffle_seed_host_gated": True,
    "seats": 4,
    "seat_range": [2, 9],
    "reveal_complete": True,
    "shuffle_required": False,
    "labels_leak_hidden": False,
}

if __name__ == "__main__":
    bad = validate(GOOD)
    assert not bad, bad
    print("hidden_info_reveal_audit_guard: self-check PASS")
