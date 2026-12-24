#!/usr/bin/env python3
"""View rejection-reason / frontier as-of guard (#22402, IDEA-0343).

CLI, explorer and web views show waiting, voided and frozen events with
explicit reasons ("voided: concurrent with R", "waiting: missing X",
"frozen: fork at seq n"), and "as of" means an event-store frontier,
not a clock time. This guard names: a non-applied event shown without
its reason, a reason that does not match the state, a generic reason,
"as of" presented as clock time or without a frontier, a surface that
omits reasons, and an unknown event state.
"""

REASON_KIND = {"waiting": "missing", "voided": "concurrent", "frozen": "fork"}
STATES = set(REASON_KIND) | {"applied"}


def evaluate(snap):
    f = []
    state = snap.get("event_state")
    if state not in STATES:
        f.append("unknown-event-state")
    elif state in REASON_KIND:
        if not snap.get("reason"):
            f.append("rejection-reason-missing")
        elif snap.get("reason") in ("error", "rejected", "failed"):
            f.append("reason-not-explicit")
        elif snap.get("reason_kind") != REASON_KIND[state]:
            f.append("reason-state-mismatch")
    elif state == "applied" and snap.get("reason"):
        f.append("applied-with-rejection-reason")
    if snap.get("as_of_kind") == "clock":
        f.append("as-of-clock-not-frontier")
    elif snap.get("as_of_kind") != "frontier" or not snap.get("frontier"):
        f.append("as-of-frontier-missing")
    if snap.get("surfaces_missing_reason"):
        f.append("surface-missing-reason")
    return f


def _self_check():
    ok = {
        "event_state": "voided",
        "reason": "voided: concurrent with R",
        "reason_kind": "concurrent",
        "as_of_kind": "frontier",
        "frontier": "seq:42",
    }
    assert evaluate(ok) == []
    assert "rejection-reason-missing" in evaluate(dict(ok, reason=None))
    print("view_rejection_reason_guard self-check OK")


if __name__ == "__main__":
    _self_check()
