#!/usr/bin/env python3
"""Full bounded hydration adapter + navigable summary guard (#9461, HYD-04).

Hydration fetches every required source (queue, issues, PRs, comments,
reviews, checks) under explicit bounds, marks truncation/partiality
truthfully, and emits a navigable summary whose links resolve. Names:
required source missing, unbounded fetch, truncation unmarked, partial
reported complete, summary not navigable, summary link unresolved,
freshness unknown presented fresh, duplicate entity in summary.
"""

REQUIRED = ("queue", "issues", "prs", "comments", "reviews", "checks")


def evaluate(snap):
    f = []
    fetched = snap.get("sources_fetched") or []
    if any(s not in fetched for s in REQUIRED):
        f.append("required-source-missing")
    if not snap.get("fetch_bound") or snap["fetch_bound"] <= 0:
        f.append("unbounded-fetch")
    if snap.get("truncated_sources") and not snap.get("truncation_marked"):
        f.append("truncation-unmarked")
    if snap.get("partial") and snap.get("reported_complete"):
        f.append("partial-as-complete")
    if not snap.get("summary_sections"):
        f.append("summary-not-navigable")
    links = snap.get("summary_links") or []
    targets = snap.get("summary_targets") or []
    if any(link not in targets for link in links):
        f.append("summary-link-unresolved")
    if not snap.get("fetched_at") and snap.get("presented_fresh"):
        f.append("freshness-unknown-as-fresh")
    ids = snap.get("entity_ids") or []
    if len(ids) != len(set(ids)):
        f.append("duplicate-entity")
    return f


def _self_check():
    ok = {
        "sources_fetched": list(REQUIRED),
        "fetch_bound": 500,
        "truncated_sources": [],
        "truncation_marked": True,
        "partial": False,
        "reported_complete": True,
        "summary_sections": ["queue", "issues"],
        "summary_links": ["#queue"],
        "summary_targets": ["#queue"],
        "fetched_at": "2026-12-24T00:00:00Z",
        "presented_fresh": True,
        "entity_ids": ["a", "b"],
    }
    assert evaluate(ok) == []
    assert "partial-as-complete" in evaluate(dict(ok, partial=True))
    print("bounded_hydration_summary_guard self-check OK")


if __name__ == "__main__":
    _self_check()
