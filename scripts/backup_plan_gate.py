#!/usr/bin/env python3
"""GitHub-backup plan gate (code#24149).

One fleet repo withheld pending giant-fork review must not hard-fail
publishing for every other repo; a repo missing with no pending-review
record is a real plan bug and must fail closed. Admission past the
fork-size cap needs a recorded exception, never a silent default.
Pure policy core over plan data.
"""

from __future__ import annotations

FLEET_REPOS = (
    "developing-today/code",
    "developing-today/fleet",
    "developing-today-forks/opencode",
    "developing-today-forks/openchamber",
)
GIANT_FORK_CAP_MB = 500


def classify_fork(size_mb: int, exception: dict | None = None) -> str:
    """planned | pending-review | planned-by-exception."""
    if size_mb < GIANT_FORK_CAP_MB:
        return "planned"
    if exception and exception.get("approver"):
        return "planned-by-exception"
    return "pending-review"


def evaluate_plan(
    plan_entries: list[str],
    pending_review: list[str],
    fleet_repos: tuple[str, ...] = FLEET_REPOS,
) -> tuple[str, list[str], list[str]]:
    """Return (action, publishable, problems).

    action: publish | publish-partial | refuse.
    """
    problems: list[str] = []
    seen: set[str] = set()
    for entry in plan_entries:
        if entry in seen:
            problems.append(f"duplicate plan entry: {entry}")
        seen.add(entry)
    missing = [r for r in fleet_repos if r not in seen]
    unexplained = [r for r in missing if r not in pending_review]
    if unexplained:
        problems.append(
            "fleet repos missing from backup plan with no pending-review "
            f"record: {', '.join(unexplained)}"
        )
        return "refuse", [], problems
    publishable = [r for r in fleet_repos if r in seen]
    if missing:
        problems.append(
            f"withheld pending giant-fork review: {', '.join(missing)} "
            "(publish the rest; admission is a recorded decision)"
        )
        return "publish-partial", publishable, problems
    return "publish", publishable, problems


def _self_check() -> None:
    plan = [r for r in FLEET_REPOS if "openchamber" not in r]
    action, pub, _ = evaluate_plan(plan, ["developing-today-forks/openchamber"])
    assert action == "publish-partial" and len(pub) == 3
    assert evaluate_plan(plan, [])[0] == "refuse"
    assert classify_fork(535) == "pending-review"
    print("backup_plan_gate self-check ok")


if __name__ == "__main__":
    _self_check()
