#!/usr/bin/env python3
"""Closure-audit classification core (#7079).

Every closed issue/PR gets double-checked at the evidence standard:
a closure is legitimate-linked when a merged PR or closing commit is
on the timeline, legitimate-by-record when the evidence lives in
agent-note comments (merge SHAs, supersession, decommission),
disposition when closed not_planned/duplicate, and no-evidence
otherwise -- the only class that needs a human read. Unmerged
branches classify by whether they still carry unlanded commits.
"""

import re

_SHA = re.compile(r"\b[0-9a-f]{7,40}\b")
_RECORD_WORDS = ("superseded", "decommission", "merged", "landed")


def classify_closure(
    state_reason, timeline_merged_pr=False, closing_commit=False, comments=()
):
    if state_reason in ("not_planned", "duplicate"):
        return "disposition"
    if timeline_merged_pr or closing_commit:
        return "legitimate-linked"
    for c in comments:
        low = c.lower()
        if (
            "agent note" in low
            and _SHA.search(c)
            and any(w in low for w in _RECORD_WORDS)
        ):
            return "legitimate-by-record"
    return "no-evidence"


def classify_branch(merged, ahead_commits, age_days, stale_days=30):
    if merged:
        return "merged"
    if ahead_commits > 0:
        return "unmerged-with-commits"
    if age_days > stale_days:
        return "stale-empty"
    return "empty"


def tranche_summary(classes):
    n = len(classes)
    counts = {}
    for c in classes:
        counts[c] = counts.get(c, 0) + 1
    legit = counts.get("legitimate-linked", 0) + counts.get("legitimate-by-record", 0)
    return {
        "n": n,
        "counts": counts,
        "legitimate_rate": (legit / n) if n else None,
        "needs_read": counts.get("no-evidence", 0),
    }
