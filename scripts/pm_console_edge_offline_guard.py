#!/usr/bin/env python3
"""Guard for #12518: pm-console edge acts while the laptop is away.

Bounded slice: the offline-mode decision table. When the laptop has not
reported for ~a minute the edge reads fresh and performs one-call writes
itself; multi-step actions are held for the laptop's return; a new prompt
files the issue and marks it for enqueue-on-return (never blind SQL).
While the laptop is fresh the edge must not act (no split-brain).
"""

from __future__ import annotations

STALE_AFTER_S = 60
EDGE_READS = {"board", "pull-requests", "ranked-issues", "prompts"}
ONE_CALL_WRITES = {"reply-prompt", "close-prompt", "comment", "rank-issue", "move-task"}
HELD_ACTIONS = {
    "dispatch-session",
    "merge-pr",
    "run-command",
    "enqueue-task",
    "edit-config",
}


def edge_mode(laptop_age_s: float | None) -> str:
    if laptop_age_s is None:
        return "unknown"  # never reported: do not act
    return "edge-acts" if laptop_age_s >= STALE_AFTER_S else "laptop-owns"


def decide(action: str, laptop_age_s: float | None) -> str:
    mode = edge_mode(laptop_age_s)
    if mode != "edge-acts":
        return "defer-to-laptop"
    if action in EDGE_READS or action in ONE_CALL_WRITES:
        return "edge-now"
    if action == "new-prompt":
        return "file-issue-mark-enqueue-on-return"
    if action in HELD_ACTIONS:
        return "hold-for-laptop"
    return "refuse-unknown-action"


def validate_edge_state(state: dict) -> list[str]:
    findings = []
    if (
        state.get("mode") == "edge-acts"
        and state.get("laptop_age_s", 0) < STALE_AFTER_S
    ):
        findings.append("edge-acting-while-laptop-fresh")
    if state.get("serves_stale_state") and not state.get("stale_age_labelled"):
        findings.append("stale-state-without-age-label")
    if state.get("writes_queue_sql_directly"):
        findings.append("blind-queue-sql-write")
    if state.get("held_actions_dropped"):
        findings.append("held-actions-dropped")
    if state.get("new_prompt_enqueues_via_binary"):
        findings.append("edge-shells-to-fleet-binary")
    return findings


def _self_check() -> None:
    assert decide("board", 120) == "edge-now"
    assert decide("board", 10) == "defer-to-laptop"
    assert decide("new-prompt", 120) == "file-issue-mark-enqueue-on-return"
    assert decide("merge-pr", 120) == "hold-for-laptop"
    print("pm_console_edge_offline_guard self-check ok")


if __name__ == "__main__":
    _self_check()
