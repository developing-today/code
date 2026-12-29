#!/usr/bin/env python3
"""Git-hygiene sweep classification core (#4604).

The standing sweep reconciles publication (push fleet branches, PR
finished queue branches, classify dirty trees, flag divergent
duplicates) and cleans idle build artifacts without ever touching
live worktrees or primary clones. This module is the pure decision
core: given one branch/tree record it names exactly one action and
the reason, so a sweep run is auditable record by record instead of
re-deriving policy inline.

Safety invariants, in priority order:
- A primary clone or a live worktree is never reaped and never has
  artifacts cleaned, whatever else is true of it.
- A dirty tree is only ever classified and reported; the sweep never
  auto-commits, stashes, or discards uncommitted work.
- Divergence (ahead and behind) is flagged for a human/agent merge,
  never force-pushed over.
- Ahead-only clean branches publish: push when no PR exists yet is
  still "publish" (push first, then PR), an existing open PR means
  the branch is already reconciled.
"""

from collections import Counter

ACTIONS = frozenset(
    {
        "keep",
        "publish",
        "already-published",
        "flag-divergent",
        "classify-dirty",
        "reap-candidate",
        "flag-upstream-gone",
        "protected",
    }
)

ARTIFACT_KINDS = frozenset(
    {"target", "node_modules", ".bun-cache", "go-build", "sccache"}
)
DEFAULT_IDLE_REAP_DAYS = 14
DEFAULT_IDLE_ARTIFACT_DAYS = 3


def classify(record, idle_reap_days=DEFAULT_IDLE_REAP_DAYS):
    """Return (action, reason) for one branch/tree record dict."""
    name = record.get("branch") or record.get("path") or "<unnamed>"
    if record.get("is_primary") or record.get("is_live_worktree"):
        which = "primary clone" if record.get("is_primary") else "live worktree"
        return ("protected", f"{name}: {which} is never swept")
    ahead = int(record.get("ahead") or 0)
    behind = int(record.get("behind") or 0)
    if record.get("dirty"):
        return (
            "classify-dirty",
            f"{name}: uncommitted work is reported, never auto-handled",
        )
    if ahead and behind:
        return (
            "flag-divergent",
            f"{name}: ahead {ahead} and behind {behind}; merge, never force",
        )
    if record.get("upstream_gone") and ahead:
        return (
            "flag-upstream-gone",
            f"{name}: upstream deleted with {ahead} unpushed commit(s)",
        )
    if ahead:
        if record.get("has_open_pr"):
            return ("already-published", f"{name}: ahead {ahead} with an open PR")
        return ("publish", f"{name}: ahead {ahead}, clean, no PR yet")
    idle = record.get("idle_days")
    if record.get("merged") and idle is not None and idle >= idle_reap_days:
        return (
            "reap-candidate",
            f"{name}: merged and idle {idle}d >= {idle_reap_days}d",
        )
    return ("keep", f"{name}: nothing to reconcile")


def artifact_cleanup_eligible(record, idle_days=DEFAULT_IDLE_ARTIFACT_DAYS):
    """Idle build artifacts only; live/primary trees are untouchable."""
    if record.get("is_primary") or record.get("is_live_worktree"):
        return False
    if record.get("kind") not in ARTIFACT_KINDS:
        return False
    idle = record.get("idle_days")
    return idle is not None and idle >= idle_days


def summarize(records, idle_reap_days=DEFAULT_IDLE_REAP_DAYS):
    """Action counts plus the flagged records, deterministically ordered."""
    counts = Counter()
    flagged = []
    for record in records:
        action, reason = classify(record, idle_reap_days)
        counts[action] += 1
        if action.startswith("flag-") or action == "classify-dirty":
            flagged.append((action, reason))
    return {"counts": dict(sorted(counts.items())), "flagged": sorted(flagged)}
