#!/usr/bin/env python3
"""PM projection & mobile control surface guard (#9201, lane JJ slice).

Pure reference model for the Track A contract: the orchestrator is the
single writer of GitHub Project fields; aggregator/projector/board are
projections and authorized control surfaces, never second owners. Board
states are a closed set; Ready means executable (High-and-above priority,
explicitly prepared, owner-assigned); claimed items show agent/session;
parked/blocked items retain last worker, checkpoint, reason, blockers and
an actionable next-agent note. Hierarchy (native sub-issue parents) stays
distinct from hard dependencies (native blockedBy). Mobile operation
states are shown separately and verified-complete requires verification.
Host/live wiring remains on the umbrella.
"""

BOARD_STATES = frozenset(
    {
        "inbox_triage",
        "backlog",
        "ready",
        "in_progress",
        "review",
        "blocked",
        "parked",
        "done",
    }
)
OPERATION_STATES = frozenset(
    {
        "accepted",
        "running",
        "pending_external_sync",
        "blocked",
        "conflicted",
        "verified_complete",
    }
)
EXECUTABLE_PRIORITIES = frozenset({"critical", "high"})
CONSEQUENTIAL_ACTIONS = frozenset(
    {
        "reprioritize",
        "state_change",
        "direct_dispatch",
        "live_instruction",
    }
)


class ProjectionError(ValueError):
    pass


def check_field_write(writer, field):
    """Only the orchestrator writes Project fields; projections read."""
    if writer != "orchestrator":
        raise ProjectionError(
            f"{writer!r} may not write Project field {field!r}: "
            "orchestrator is the single writer"
        )
    if not field:
        raise ProjectionError("field name required")
    return True


def is_ready(item):
    """Ready = executable High-and-above + prepared + owner-assigned."""
    return bool(
        item.get("priority") in EXECUTABLE_PRIORITIES
        and item.get("prepared")
        and item.get("owner")
    )


def validate_board_item(item):
    state = item.get("state")
    if state not in BOARD_STATES:
        raise ProjectionError(f"unknown board state {state!r}")
    if state == "ready" and not is_ready(item):
        raise ProjectionError(
            "ready requires high/critical priority, prepared, and owner"
        )
    if item.get("claimed") and not (item.get("agent") and item.get("session")):
        raise ProjectionError("claimed items must show agent and session")
    if state in ("blocked", "parked"):
        for key in ("last_worker", "checkpoint", "reason", "next_note"):
            if not item.get(key):
                raise ProjectionError(f"{state} item must retain {key}")
        if state == "blocked" and not item.get("blockers"):
            raise ProjectionError("blocked item must name its blockers")
    return True


def check_edge(kind, source, target, existing=()):
    """Hierarchy and hard dependencies are distinct edge families."""
    if kind not in ("parent_of", "blocked_by"):
        raise ProjectionError(f"unknown edge kind {kind!r}")
    if source == target:
        raise ProjectionError("self edge refused")
    for other_kind, other_source, other_target in existing:
        if (other_source, other_target) == (source, target) and other_kind != kind:
            raise ProjectionError(
                "same pair cannot be both hierarchy and hard dependency"
            )
    return True


def check_operation(action, state, *, confirmed=False, verified=False):
    if state not in OPERATION_STATES:
        raise ProjectionError(f"unknown operation state {state!r}")
    if action in CONSEQUENTIAL_ACTIONS and not confirmed:
        raise ProjectionError(f"consequential action {action!r} requires confirmation")
    if state == "verified_complete" and not verified:
        raise ProjectionError(
            "verified_complete requires a verification result, "
            "not merely a finished request"
        )
    return True


def _self_check():
    check_field_write("orchestrator", "Status")
    assert is_ready({"priority": "high", "prepared": True, "owner": "felix"})
    assert not is_ready({"priority": "normal", "prepared": True, "owner": "felix"})
    validate_board_item(
        {
            "state": "parked",
            "last_worker": "lane",
            "checkpoint": "c",
            "reason": "r",
            "next_note": "resume",
        }
    )
    check_edge("parent_of", 1, 2)
    check_operation("search", "running")
    print("pm_projection_guard self-check ok")


if __name__ == "__main__":
    _self_check()
