#!/usr/bin/env python3
"""Unowned PR batch disposition planner (#7297).

Pure core for branch-disposition triage: per PR, validate the work is
real and current; the outcome is close-with-reason or route to a
follow-on fix task. Duplicate families must be resolved pairwise
before either member is routed, and triage itself never counts as
done. No GitHub I/O; callers supply the census.
"""

from __future__ import annotations

from dataclasses import dataclass

CLOSE = "close"
ROUTE = "route-to-fix"
HOLD_PAIR = "hold-duplicate-pair"
HOLD_STALE = "hold-needs-revalidation"


@dataclass(frozen=True)
class PullRequest:
    number: int
    repo: str
    real_changes: bool  # ahead with real changes, not merge commits only
    current: bool  # still applies / premise still holds on main
    duplicate_family: str | None = None
    pair_resolved: bool = False  # family winner picked pairwise


def disposition(pr: PullRequest) -> tuple[str, str]:
    if pr.duplicate_family and not pr.pair_resolved:
        return (
            HOLD_PAIR,
            f"duplicate family {pr.duplicate_family!r} unresolved pairwise",
        )
    if not pr.real_changes:
        return CLOSE, "no real changes ahead of origin (merge commits / behind only)"
    if not pr.current:
        return (
            HOLD_STALE,
            "premise no longer current on main; revalidate before routing",
        )
    return ROUTE, "real and current; route to impl/finish/merge follow-on"


def plan(prs: list[PullRequest]) -> dict:
    """One triage pass over a repo's list. Triage annotates/routes only:
    `done` is always 0 here — completion belongs to the follow-on tasks
    and the closes, never to the triage pass itself."""
    by_outcome: dict[str, list[int]] = {}
    reasons: dict[int, str] = {}
    for pr in prs:
        outcome, reason = disposition(pr)
        by_outcome.setdefault(outcome, []).append(pr.number)
        reasons[pr.number] = reason
    families = {pr.duplicate_family for pr in prs if pr.duplicate_family}
    unresolved = sorted(
        f
        for f in families
        if any(pr.duplicate_family == f and not pr.pair_resolved for pr in prs)
    )
    return {
        "by_outcome": {k: sorted(v) for k, v in by_outcome.items()},
        "reasons": reasons,
        "unresolved_families": unresolved,
        "done": 0,
    }


def main() -> int:
    prs = [
        PullRequest(1, "code", True, True),
        PullRequest(2, "code", False, True),
        PullRequest(3, "code", True, False),
        PullRequest(4, "code", True, True, "fam-a"),
        PullRequest(5, "code", True, True, "fam-a", pair_resolved=True),
    ]
    result = plan(prs)
    assert result["by_outcome"][ROUTE] == [1, 5]
    assert result["by_outcome"][CLOSE] == [2]
    assert result["by_outcome"][HOLD_PAIR] == [4]
    assert result["unresolved_families"] == ["fam-a"]
    assert result["done"] == 0
    print("unowned_pr_disposition self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
