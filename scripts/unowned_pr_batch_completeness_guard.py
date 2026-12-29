#!/usr/bin/env python3
"""Unowned PR batch completeness guard (#7297).

New angle vs unowned_pr_disposition.py (per-PR outcome): the batch
record itself must reconcile — every listed PR carries exactly one
disposition, each repo has exactly one triage task, duplicate
families appear with both members, and outcome counts sum to the
batch size. Triage annotates/routes only; a batch claiming done
items from triage alone is named.
"""

from __future__ import annotations

OUTCOMES = {"close", "route-to-fix", "hold-duplicate-pair", "hold-needs-revalidation"}


def validate(batch: dict) -> list[str]:
    findings = []
    prs = batch.get("prs") or []
    if not prs:
        return ["batch lists no PRs"]
    seen = {}
    for pr in prs:
        key = (pr.get("repo"), pr.get("number"))
        if key in seen:
            findings.append(f"PR {key} listed more than once")
        seen[key] = pr
        if pr.get("disposition") not in OUTCOMES:
            findings.append(f"PR {key} has no valid disposition")
        if pr.get("disposition") == "close" and not pr.get("reason"):
            findings.append(f"PR {key} closed without a reason")
        if pr.get("disposition") == "route-to-fix" and not pr.get("follow_on"):
            findings.append(f"PR {key} routed without a follow-on task")
    repos = {pr.get("repo") for pr in prs}
    tasks = batch.get("triage_tasks") or {}
    for repo in sorted(r for r in repos if r):
        if repo not in tasks:
            findings.append(f"repo {repo} has no triage task")
    for repo in sorted(tasks):
        if repo not in repos:
            findings.append(f"triage task for repo {repo} with no listed PRs")
    families = {}
    for pr in prs:
        if pr.get("duplicate_family"):
            families.setdefault(pr["duplicate_family"], []).append(pr)
    for fam, members in sorted(families.items()):
        if len(members) < 2:
            findings.append(f"duplicate family {fam!r} lists only one member")
        if any(
            m.get("disposition") not in (None, "hold-duplicate-pair") for m in members
        ) and not batch.get("families_resolved", {}).get(fam):
            findings.append(
                f"duplicate family {fam!r} routed before pairwise resolution"
            )
    counts = batch.get("outcome_counts") or {}
    if counts and sum(counts.values()) != len(prs):
        findings.append("outcome counts do not sum to batch size")
    if batch.get("done_from_triage"):
        findings.append("triage counted as done; completion belongs to follow-ons")
    return findings


def _good() -> dict:
    return {
        "prs": [
            {
                "repo": "code",
                "number": 1,
                "disposition": "close",
                "reason": "behind only",
            },
            {
                "repo": "code",
                "number": 2,
                "disposition": "route-to-fix",
                "follow_on": "task-9",
            },
            {
                "repo": "opencode",
                "number": 3,
                "disposition": "hold-duplicate-pair",
                "duplicate_family": "fam-a",
            },
            {
                "repo": "opencode",
                "number": 4,
                "disposition": "hold-duplicate-pair",
                "duplicate_family": "fam-a",
            },
        ],
        "triage_tasks": {"code": "t1", "opencode": "t2"},
        "outcome_counts": {"close": 1, "route-to-fix": 1, "hold-duplicate-pair": 2},
    }


def main() -> int:
    assert validate(_good()) == []
    bad = _good()
    bad["done_from_triage"] = 2
    assert any("triage counted" in f for f in validate(bad))
    print("unowned_pr_batch_completeness_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
