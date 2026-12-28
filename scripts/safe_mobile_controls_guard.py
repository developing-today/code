#!/usr/bin/env python3
"""Safe status, note, comment, priority controls guard (#9473, MOB-06).

Mobile controls default notes private, mirror publicly only on explicit
choice, protect blocked/parked state from casual overwrite, map scores
through the settled mapping, and stay idempotent offline. Names: note
not private by default, public mirror without explicit choice,
blocked/parked overwritten unguarded, score mapping bypassed,
destructive action unconfirmed, priority out of bounds accepted,
offline retry not idempotent, unauthenticated control accepted.
"""

PRIORITIES = ("critical", "high", "normal", "low")


def evaluate(snap):
    f = []
    if snap.get("note_default_visibility") != "private":
        f.append("note-not-private-by-default")
    if snap.get("public_mirror") and not snap.get("mirror_explicit"):
        f.append("public-mirror-not-explicit")
    if snap.get("overwrites_blocked_parked") and not snap.get("blocked_parked_guard"):
        f.append("blocked-parked-overwritten")
    if snap.get("score_set") and not snap.get("score_mapping_applied"):
        f.append("score-mapping-bypassed")
    if snap.get("destructive") and not snap.get("confirmed"):
        f.append("destructive-unconfirmed")
    if snap.get("priority_set") and snap.get("priority") not in PRIORITIES:
        f.append("priority-out-of-bounds")
    if snap.get("offline_retried") and not snap.get("idempotency_key"):
        f.append("offline-retry-not-idempotent")
    if snap.get("control_applied") and not snap.get("authenticated"):
        f.append("unauthenticated-control")
    return f


def _self_check():
    ok = {
        "note_default_visibility": "private",
        "public_mirror": True,
        "mirror_explicit": True,
        "overwrites_blocked_parked": True,
        "blocked_parked_guard": True,
        "score_set": True,
        "score_mapping_applied": True,
        "destructive": True,
        "confirmed": True,
        "priority_set": True,
        "priority": "high",
        "offline_retried": True,
        "idempotency_key": "k1",
        "control_applied": True,
        "authenticated": True,
    }
    assert evaluate(ok) == []
    assert "public-mirror-not-explicit" in evaluate(dict(ok, mirror_explicit=False))
    print("safe_mobile_controls_guard self-check OK")


if __name__ == "__main__":
    _self_check()
