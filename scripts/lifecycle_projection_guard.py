#!/usr/bin/env python3
"""Lifecycle projection / claim binding guard (#9469, MOB-02).

Lifecycle facets map to board columns with precedence blocked/parked >
eligible Ready > Backlog; In Progress requires verified task/session
evidence. Names: blocked shown Ready, parked shown Ready, ineligible
shown Ready, In Progress without session evidence, claim unbound to
task, stale projection shown fresh, column without provenance, eligible
buried in Backlog.
"""


def evaluate(snap):
    f = []
    col = snap.get("column")
    if snap.get("blocked") and col == "Ready":
        f.append("blocked-shown-ready")
    if snap.get("parked") and col == "Ready":
        f.append("parked-shown-ready")
    if col == "Ready" and not snap.get("eligible"):
        f.append("ineligible-shown-ready")
    if col == "In Progress" and not snap.get("session_evidence"):
        f.append("in-progress-without-evidence")
    if col == "In Progress" and not snap.get("task_bound"):
        f.append("claim-unbound")
    if snap.get("projection_stale") and snap.get("shown_fresh"):
        f.append("stale-shown-fresh")
    if not snap.get("provenance"):
        f.append("provenance-missing")
    if (
        snap.get("eligible")
        and not snap.get("blocked")
        and not snap.get("parked")
        and col == "Backlog"
    ):
        f.append("eligible-in-backlog")
    return f


def _self_check():
    ok = {"column": "Ready", "eligible": True, "provenance": "task:1"}
    assert evaluate(ok) == []
    assert "blocked-shown-ready" in evaluate(dict(ok, blocked=True))
    print("lifecycle_projection_guard self-check OK")


if __name__ == "__main__":
    _self_check()
