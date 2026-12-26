#!/usr/bin/env python3
"""Compound-part lifecycle core (#21732, design #21484).

Pure policy for WorldPaneMux compound parts: lifecycle states,
fault/restart budget (bounded restarts inside a window, then the
part is quarantined rather than crash-looping the compound),
crash containment (a part fault never takes siblings down), and
focus/shortcut negotiation (exactly one part owns focus; global
shortcuts win over part-local ones).
"""

from __future__ import annotations

STATES = {"created", "running", "suspended", "faulted", "quarantined", "stopped"}
TRANSITIONS = {
    ("created", "start"): "running",
    ("running", "suspend"): "suspended",
    ("suspended", "resume"): "running",
    ("running", "fault"): "faulted",
    ("faulted", "restart"): "running",
    ("faulted", "quarantine"): "quarantined",
    ("quarantined", "reset"): "created",
    ("running", "stop"): "stopped",
    ("suspended", "stop"): "stopped",
    ("faulted", "stop"): "stopped",
}
MAX_RESTARTS = 3
RESTART_WINDOW_S = 60


class LifecycleError(ValueError):
    pass


def transition(state, event):
    if state not in STATES:
        raise LifecycleError(f"unknown state {state}")
    if (state, event) not in TRANSITIONS:
        raise LifecycleError(f"no transition {state} --{event}-->")
    return TRANSITIONS[(state, event)]


def restart_decision(
    fault_times_s, now_s, max_restarts=MAX_RESTARTS, window_s=RESTART_WINDOW_S
):
    """Restart while the fault count inside the window is under
    budget; at budget the part quarantines and siblings keep
    running (containment)."""
    recent = [t for t in fault_times_s if now_s - t < window_s]
    if len(recent) >= max_restarts:
        return {
            "action": "quarantine",
            "siblings": "keep-running",
            "recent_faults": len(recent),
        }
    return {
        "action": "restart",
        "siblings": "keep-running",
        "recent_faults": len(recent),
    }


def negotiate_focus(parts, requested):
    """Exactly one running part owns focus; a request for a
    non-running or unknown part is refused, focus unchanged."""
    by_id = {p["id"]: p for p in parts}
    if requested not in by_id:
        raise LifecycleError("unknown part")
    if by_id[requested]["state"] != "running":
        return {
            "focus": next((p["id"] for p in parts if p.get("focused")), None),
            "granted": False,
        }
    return {"focus": requested, "granted": True}


def resolve_shortcut(key, global_map, part_map):
    """Global shortcuts win; part-local bindings only fire for keys
    the compound does not claim."""
    if key in (global_map or {}):
        return {"scope": "global", "command": global_map[key]}
    if key in (part_map or {}):
        return {"scope": "part", "command": part_map[key]}
    return None


def _self_check():
    assert transition("running", "fault") == "faulted"
    assert restart_decision([0, 10, 20], 30)["action"] == "quarantine"
    assert restart_decision([0], 3600)["action"] == "restart"
    print("compound_part_lifecycle self-check ok")


if __name__ == "__main__":
    _self_check()
