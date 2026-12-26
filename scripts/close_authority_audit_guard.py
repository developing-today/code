#!/usr/bin/env python3
"""Close-authority audit policy core (#10136).

Bounded slice: automation must never close an issue as a side effect.
Every close carries an authorized actor and a recorded reason; mirrored
state (board column, status label, queue row) moving is never itself a
close; a Refs-only PR merge never closes. Live wiring stays open.
"""

from __future__ import annotations

import sys

AUTHORIZED_CLOSERS = {"drew", "felix-verified", "issue-author"}


def validate_close_event(event: dict) -> list[str]:
    findings: list[str] = []
    if event.get("closed_by") not in AUTHORIZED_CLOSERS:
        findings.append(f"unauthorized closer {event.get('closed_by')!r}")
    if not event.get("reason_recorded"):
        findings.append("every close records its reason")
    if event.get("trigger") == "board_column_move":
        findings.append("mirrored board-column move must never close an issue")
    if event.get("trigger") == "status_label_sync":
        findings.append("status-label sync must never close an issue")
    if event.get("trigger") == "queue_row_terminal":
        findings.append("queue row reaching terminal must never close an issue")
    if event.get("trigger") == "refs_only_pr_merge":
        findings.append("Refs-only PR merge must never close an issue")
    if event.get("automation_closed_without_verification"):
        findings.append("automation close requires verified completion evidence")
    if event.get("reopen_suppressed"):
        findings.append("reopen after a wrong close must never be suppressed")
    return findings


def _self_check() -> int:
    ev = {
        "closed_by": "felix-verified",
        "reason_recorded": True,
        "trigger": "verified_completion",
    }
    assert validate_close_event(ev) == []
    assert validate_close_event(dict(ev, trigger="board_column_move"))
    assert validate_close_event(dict(ev, closed_by="kaneo-sync"))
    print("close_authority_audit_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
