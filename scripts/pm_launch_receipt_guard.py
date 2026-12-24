#!/usr/bin/env python3
"""Auditable launch receipt and acceptance fixture guard core for #9447 (lane LZ, effort/m tranche 17).

Bounded slice only: validates a declared design/record shape. Live wiring,
adoption and deployment remain with the umbrella issue.
"""


def audit(d):
    f = []
    r = d.get("receipt") or {}
    for k in ("item_id", "session_id", "task_id", "worker", "launched_at", "head_sha"):
        if not r.get(k):
            f.append(f"launch receipt missing {k}")
    if not d.get("receipt_before_handoff"):
        f.append("receipt must be recorded before/at handoff, not reconstructed after")
    if d.get("receipt_mutable"):
        f.append("launch receipt must be immutable once written")
    if not d.get("binding_comment"):
        f.append("binding comment must link session/task/issue")
    if not d.get("acceptance_fixture"):
        f.append("acceptance fixture must exercise one complete receipt end to end")
    if d.get("claims_launch_without_engagement"):
        f.append("a launch is not claimed without verified engagement")
    if not d.get("refusal_recorded_verbatim"):
        f.append("a refused launch must be recorded verbatim, not paraphrased")
    return f


def good():
    return {
        "receipt": {
            "item_id": "9447",
            "session_id": "s1",
            "task_id": "t1",
            "worker": "felix",
            "launched_at": "2026-12-24T00:00:00Z",
            "head_sha": "abc",
        },
        "receipt_before_handoff": True,
        "binding_comment": True,
        "acceptance_fixture": True,
        "refusal_recorded_verbatim": True,
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("pm_launch_receipt_guard self-check OK")
