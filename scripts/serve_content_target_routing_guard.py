#!/usr/bin/env python3
"""Serve web-binding content-target routing guard (#22387, IDEA-0329).

A web listener's content target is carried and validated in phase 1
and must be routed (per-listener content selection in `id serve`).
This guard names: a target not carried, an unvalidated target, a
validated-but-unrouted target, missing per-listener selection, an
unknown target silently defaulting, an unauthorized target for the
listener, and serving before routing is resolved.
"""


def evaluate(snap):
    f = []
    if not snap.get("content_target_carried"):
        f.append("content-target-not-carried")
    if not snap.get("content_target_validated"):
        f.append("content-target-unvalidated")
    if snap.get("content_target_validated") and not snap.get("content_target_routed"):
        f.append("content-target-unrouted")
    if not snap.get("per_listener_selection"):
        f.append("listener-selection-missing")
    if snap.get("unknown_target_action") == "default":
        f.append("unknown-target-defaults")
    if not snap.get("target_authorized_for_listener"):
        f.append("target-unauthorized")
    if snap.get("served") and not snap.get("content_target_routed"):
        f.append("served-before-routing")
    return f


def _self_check():
    ok = {
        "content_target_carried": True,
        "content_target_validated": True,
        "content_target_routed": True,
        "per_listener_selection": True,
        "unknown_target_action": "refuse",
        "target_authorized_for_listener": True,
        "served": True,
    }
    assert evaluate(ok) == []
    assert "content-target-unrouted" in evaluate(
        dict(ok, content_target_routed=False, served=False)
    )
    print("serve_content_target_routing_guard self-check OK")


if __name__ == "__main__":
    _self_check()
