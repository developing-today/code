#!/usr/bin/env python3
"""Lifecycle checks for needs-drew alert incidents (#8605)."""

from __future__ import annotations

from typing import Any


def assess_incident(
    *,
    ledger_id: str,
    incident_key: str | None,
    incident_status: str | None,
    answer_recorded: bool = False,
    task_cancelled_without_answer: bool = False,
    close_attempted: bool = False,
    readback_status: str | None = None,
    manual_store_write: bool = False,
    push_after_answer: bool = False,
) -> dict[str, Any]:
    """An answered/cancelled question must close through the answer path.

    A hand-written store close may clean the board, but it does not satisfy
    the acceptance proof; the readback must be closed without that write.
    """
    findings: list[str] = []
    expected_key = f"needs-drew:{ledger_id}" if ledger_id else None
    if not ledger_id or ":" in ledger_id:
        findings.append("invalid_ledger_id")
    if incident_key != expected_key:
        findings.append("incident_key_mismatch")
    if incident_status not in {"open", "closed", None}:
        findings.append("unknown_incident_status")
    if readback_status not in {"open", "closed", None}:
        findings.append("unknown_readback_status")

    terminal_question = answer_recorded or task_cancelled_without_answer
    if terminal_question and not close_attempted:
        findings.append("terminal_question_without_close_attempt")
    if terminal_question and readback_status != "closed":
        findings.append("terminal_question_incident_not_closed_in_readback")
    if manual_store_write:
        findings.append("manual_store_write_does_not_prove_answer_close")
    if push_after_answer:
        findings.append("push_after_answer")
    if not terminal_question and close_attempted:
        findings.append("incident_closed_before_answer_or_cancellation")

    ready = terminal_question and not findings and readback_status == "closed"
    return {
        "status": "ready"
        if ready
        else ("waiting" if not terminal_question and not findings else "failed"),
        "findings": sorted(set(findings)),
        "expected_key": expected_key,
    }


def _self_check() -> None:
    result = assess_incident(
        ledger_id="proof-8568-needs-drew",
        incident_key="needs-drew:proof-8568-needs-drew",
        incident_status="closed",
        answer_recorded=True,
        close_attempted=True,
        readback_status="closed",
    )
    assert result["status"] == "ready", result
    print("needs_drew_incident_guard self-check ok")


if __name__ == "__main__":
    _self_check()
