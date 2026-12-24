#!/usr/bin/env python3
"""Open-PR clearance: every open PR merged, fixed+merged, or tasked (#14166). Bounded guard slice, Lane KW."""


def audit(prs):
    f = []
    for p in prs:
        n = p.get("number")
        d = p.get("disposition")
        if d not in ("merged", "fixed_merged", "tasked", "open"):
            f.append(f"pr {n}: unknown disposition {d!r}")
            continue
        if d == "open":
            if not p.get("task_id"):
                f.append(f"pr {n}: open without task")
            if p.get("age_days", 0) > 30 and not p.get("owner"):
                f.append(f"pr {n}: stale >30d without owner")
            if p.get("draft") and p.get("age_days", 0) > 14:
                f.append(f"pr {n}: draft stale >14d")
            if p.get("conflicting") and not p.get("task_id"):
                f.append(f"pr {n}: conflicting without task")
        if d == "tasked" and not p.get("task_id"):
            f.append(f"pr {n}: tasked without task_id")
        if d in ("merged", "fixed_merged") and not p.get("merge_sha"):
            f.append(f"pr {n}: merged without merge_sha")
        if p.get("verified") is False and d in ("merged", "fixed_merged"):
            f.append(f"pr {n}: merged unverified")
    return f


def self_check():
    assert (
        audit(
            [
                {
                    "number": 1,
                    "disposition": "merged",
                    "merge_sha": "abc",
                    "verified": True,
                }
            ]
        )
        == []
    )
    assert (
        audit(
            [
                {
                    "number": 2,
                    "disposition": "open",
                    "task_id": 9,
                    "owner": "x",
                    "age_days": 40,
                }
            ]
        )
        == []
    )
    assert any(
        "without task" in x for x in audit([{"number": 3, "disposition": "open"}])
    )
    assert any(
        "stale >30d" in x
        for x in audit(
            [{"number": 4, "disposition": "open", "task_id": 1, "age_days": 31}]
        )
    )
    assert any(
        "draft stale" in x
        for x in audit(
            [
                {
                    "number": 5,
                    "disposition": "open",
                    "task_id": 1,
                    "draft": True,
                    "age_days": 15,
                }
            ]
        )
    )
    assert any(
        "conflicting" in x
        for x in audit([{"number": 6, "disposition": "open", "conflicting": True}])
    )
    assert any(
        "without merge_sha" in x
        for x in audit([{"number": 7, "disposition": "merged"}])
    )
    assert any(
        "unverified" in x
        for x in audit(
            [
                {
                    "number": 8,
                    "disposition": "fixed_merged",
                    "merge_sha": "a",
                    "verified": False,
                }
            ]
        )
    )
    return True


if __name__ == "__main__":
    self_check()
    print("open_pr_clearance_guard self-check OK")
