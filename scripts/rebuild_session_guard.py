#!/usr/bin/env python3
"""Auto-rebuild interactive-session guard policy (code#20473).

Decision of record: keep the guard — never switch under an active
interactive session. Locked/idle does not pass without evidence a switch
is safe. But deferral must not be silent forever: consecutive deferrals
escalate, naming the blocking session and how long the host has waited.
"""

from __future__ import annotations

BLOCKING_TYPES = {"tty", "x11", "wayland"}
ESCALATE_AFTER = 3


def decide(sessions, consecutive_deferrals=0):
    """sessions: list of dicts {id, class, type, active, idle, locked}."""
    if not isinstance(sessions, list):
        return {"action": "refuse", "reason": "session list malformed"}
    blockers = []
    for s in sessions:
        if not isinstance(s, dict):
            return {"action": "refuse", "reason": "session entry malformed"}
        if (
            s.get("class") == "user"
            and s.get("type") in BLOCKING_TYPES
            and s.get("active")
        ):
            blockers.append(s)
    if not blockers:
        return {"action": "switch", "reason": "no active interactive session"}
    names = ",".join(str(b.get("id", "?")) for b in blockers)
    # Locked or idle is NOT evidence of safety (decision of record).
    if consecutive_deferrals + 1 >= ESCALATE_AFTER:
        return {
            "action": "defer-escalate",
            "blockers": names,
            "reason": f"{consecutive_deferrals + 1} consecutive deferrals; "
            "host is stale behind session(s) " + names,
        }
    return {
        "action": "defer",
        "blockers": names,
        "reason": "active interactive session present",
    }


def _self_check():
    assert decide([])["action"] == "switch"
    assert (
        decide(
            [
                {
                    "id": 8,
                    "class": "user",
                    "type": "wayland",
                    "active": True,
                    "idle": True,
                    "locked": True,
                }
            ]
        )["action"]
        == "defer"
    )
    print("rebuild_session_guard self-check ok")


if __name__ == "__main__":
    _self_check()
