#!/usr/bin/env python3
"""Guard for #8976: main-broken epic hygiene.

Every main-branch CI failure report must carry the epic/main-broken
label, be linked as a native sub-issue, have an owner while open, not
duplicate another report for the same workflow+run, and not close
without fix evidence. New reports must get label + link at filing.
"""

from __future__ import annotations

LABEL = "epic/main-broken"
MAX_UNOWNED_DAYS = 7


def audit(children: list[dict]) -> list[str]:
    findings: list[str] = []
    seen: dict[tuple, int] = {}
    for c in children:
        n = c.get("number", "?")
        if LABEL not in (c.get("labels") or []):
            findings.append(f"#{n}: missing {LABEL} label")
        if not c.get("sub_issue"):
            findings.append(f"#{n}: not linked as native sub-issue of #8976")
        key = (c.get("workflow"), c.get("run_id"))
        if c.get("workflow") and c.get("run_id"):
            if key in seen:
                findings.append(
                    f"#{n}: duplicate report for {key[0]} run {key[1]} "
                    f"(already #{seen[key]})"
                )
            else:
                seen[key] = n
        if c.get("state") == "open":
            if not c.get("owner"):
                findings.append(f"#{n}: open main-broken report without owner")
            elif (c.get("age_days") or 0) > MAX_UNOWNED_DAYS and not c.get("triaged"):
                findings.append(f"#{n}: open >{MAX_UNOWNED_DAYS}d without triage")
        if c.get("state") == "closed" and not c.get("fix_evidence"):
            findings.append(f"#{n}: closed without fix evidence (green run / fix PR)")
    return findings


def audit_new_issue(issue: dict) -> list[str]:
    findings = []
    if LABEL not in (issue.get("labels") or []):
        findings.append(f"new report: {LABEL} label not applied at filing")
    if not issue.get("sub_issue"):
        findings.append("new report: not added as sub-issue of #8976 at filing")
    if not issue.get("workflow") or not issue.get("run_id"):
        findings.append("new report: workflow and run_id are required")
    return findings


def _self_check() -> None:
    good = [
        {
            "number": 1,
            "labels": [LABEL],
            "sub_issue": True,
            "state": "closed",
            "fix_evidence": "run 9 green",
            "workflow": "id",
            "run_id": 9,
        }
    ]
    assert audit(good) == [], audit(good)
    assert (
        audit_new_issue(
            {"labels": [LABEL], "sub_issue": True, "workflow": "id", "run_id": 9}
        )
        == []
    )
    print("main_broken_epic_guard self-check OK")


if __name__ == "__main__":
    _self_check()
