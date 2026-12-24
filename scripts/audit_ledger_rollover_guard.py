#!/usr/bin/env python3
"""Audit-ledger rollover guard (#26732).

The merged-PR audit ledger lives in issue comments; when an issue nears
the comment ceiling a continuation ledger must take over without losing
or duplicating entries. This guard names rollover defects in a snapshot:
near-ceiling with no continuation started, a continuation that does not
link back, sequence gaps/duplicates across the seam, and entries still
being appended past the ceiling.
"""

CEILING_MARGIN = 10


def evaluate(snap):
    findings = []
    count = snap.get("comment_count")
    ceiling = snap.get("comment_ceiling")
    continuation = snap.get("continuation_issue")
    if count is None or ceiling is None:
        findings.append("ceiling-unknown")
    elif count >= ceiling - CEILING_MARGIN and not continuation:
        findings.append("rollover-not-started")
    if count is not None and ceiling is not None and count > ceiling:
        findings.append("entries-past-ceiling")
    if continuation and not snap.get("continuation_backlink"):
        findings.append("continuation-backlink-missing")
    if continuation and snap.get("continuation_issue") == snap.get("issue"):
        findings.append("continuation-is-self")
    last = snap.get("last_sequence")
    nxt = snap.get("next_sequence")
    if last is not None and nxt is not None:
        if nxt <= last:
            findings.append("sequence-duplicate")
        elif nxt > last + 1:
            findings.append("sequence-gap")
    if snap.get("orphan_entries"):
        findings.append("orphan-entries")
    return findings


def _self_check():
    ok = {
        "issue": 1,
        "comment_count": 100,
        "comment_ceiling": 2500,
        "continuation_issue": None,
        "last_sequence": 40,
        "next_sequence": 41,
    }
    assert evaluate(ok) == []
    bad = dict(ok, comment_count=2495)
    assert "rollover-not-started" in evaluate(bad)
    print("audit_ledger_rollover_guard self-check OK")


if __name__ == "__main__":
    _self_check()
