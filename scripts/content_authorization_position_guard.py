#!/usr/bin/env python3
"""Separate content / authorization positions guard (#22389, IDEA-0333).

Historical reads evaluate a retained content frontier together with
current serving rules and a sufficiently fresh policy view; a cursor
obtained before group removal must not disclose the next page after
removal is learned. This guard names: a missing content frontier, a
stale policy view, stale serving rules, cursor disclosure after
removal, conflated content/authorization positions, and a historical
read served without current authorization.
"""


def evaluate(snap):
    f = []
    if not snap.get("content_frontier"):
        f.append("content-frontier-missing")
    age = snap.get("policy_age_seconds")
    bound = snap.get("policy_max_age_seconds")
    if age is None or bound is None or age > bound:
        f.append("policy-view-stale")
    if not snap.get("serving_rules_current"):
        f.append("serving-rules-stale")
    if (
        snap.get("cursor_before_removal")
        and snap.get("removal_learned")
        and snap.get("disclosed_next_page")
    ):
        f.append("cursor-discloses-after-removal")
    if snap.get("authorization_position") and snap.get(
        "authorization_position"
    ) == snap.get("content_frontier"):
        f.append("authorization-position-conflated")
    if snap.get("historical_read") and not snap.get("current_authorization_checked"):
        f.append("historical-read-without-current-auth")
    return f


def _self_check():
    ok = {
        "content_frontier": "seq:42",
        "policy_age_seconds": 10,
        "policy_max_age_seconds": 60,
        "serving_rules_current": True,
        "authorization_position": "policy:7",
        "historical_read": True,
        "current_authorization_checked": True,
    }
    assert evaluate(ok) == []
    assert "cursor-discloses-after-removal" in evaluate(
        dict(
            ok,
            cursor_before_removal=True,
            removal_learned=True,
            disclosed_next_page=True,
        )
    )
    print("content_authorization_position_guard self-check OK")


if __name__ == "__main__":
    _self_check()
