#!/usr/bin/env python3
"""Repo-fleet-monitor digest core (code#2154).

Pure divergence flagging over a run-start snapshot: the agent judges
only this compact digest, never full task/issue lists. A snapshot
older than the run that judges it is refused, and the digest carries
a mechanical input estimate against the per-run budget.
"""

from __future__ import annotations
from dataclasses import dataclass, field

BUDGET = 3_000_000  # input units per monitor run
MAX_SNAPSHOT_AGE_S = 900  # digest must be generated in-run
LIVE = {"queued", "claimed", "parked", "running"}


@dataclass(frozen=True)
class Task:
    id: int
    issue: int
    status: str
    lease_expires: float = 0.0
    park_expires: float = 0.0
    attempts: int = 0
    max_attempts: int = 3
    pr_state: str = ""  # "" | open | merged | closed
    issue_open: bool = True


@dataclass(frozen=True)
class Issue:
    number: int
    labels: tuple = ()
    fresh_note: bool = True


def divergences(tasks, issues, now):
    """Return sorted (kind, task_id, issue) mechanical flags."""
    by_issue = {i.number: i for i in issues}
    flags = []
    live_issues = set()
    for t in tasks:
        if t.status in LIVE:
            live_issues.add(t.issue)
        iss = by_issue.get(t.issue)
        labelled = bool(iss) and any(
            l.startswith(("queue/", "work/")) for l in iss.labels
        )
        if t.status in ("claimed", "running") and not labelled:
            flags.append(("claimed-but-unlabelled", t.id, t.issue))
        if t.status in ("claimed", "running") and 0 < t.lease_expires <= now:
            flags.append(("expired-lease-still-claimed", t.id, t.issue))
        if t.status == "parked" and 0 < t.park_expires <= now:
            flags.append(("expired-park", t.id, t.issue))
        if t.status in LIVE and t.pr_state in ("merged", "closed"):
            flags.append(("pr-done-task-open", t.id, t.issue))
        if t.status in LIVE and not t.issue_open:
            flags.append(("issue-closed-task-open", t.id, t.issue))
        if t.status == "queued" and t.attempts >= t.max_attempts:
            flags.append(("dead-in-queue", t.id, t.issue))
        if (
            iss
            and any(l.startswith("work/") for l in iss.labels)
            and not iss.fresh_note
        ):
            flags.append(("work-without-fresh-note", t.id, t.issue))
    for i in issues:
        if (
            any(l.startswith("queue/") for l in i.labels)
            and i.number not in live_issues
        ):
            flags.append(("labelled-but-no-live-task", 0, i.number))
    return sorted(set(flags))


def digest(tasks, issues, *, generated_at, run_started_at, now):
    """Refuse stale snapshots; bound the judged surface."""
    if generated_at < run_started_at or now - generated_at > MAX_SNAPSHOT_AGE_S:
        return {"verdict": "refuse", "reason": "snapshot not generated in-run"}
    flags = divergences(tasks, issues, now)
    # Mechanical estimate: digest rows only, never full lists.
    estimate = 200 * (len(flags) + len(tasks)) + 50 * len(issues)
    return {
        "verdict": "ok" if estimate <= BUDGET else "over-budget",
        "flags": flags,
        "estimate": estimate,
        "budget": BUDGET,
        "unenriched_sample": [i.number for i in issues if not i.labels][:20],
    }


if __name__ == "__main__":
    d = digest(
        [Task(1, 10, "claimed", lease_expires=1)],
        [Issue(10)],
        generated_at=100,
        run_started_at=100,
        now=100,
    )
    assert d["flags"], d
    print("monitor_digest self-check ok", d["flags"])
