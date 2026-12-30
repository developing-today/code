#!/usr/bin/env python3
"""Needs-drew question-age guard (#8605).

A needs-drew question must not sit silently: unanswered age past
the bound escalates, one ledger id has exactly one open question,
an answered question is closed (not left alerting), and a
cancelled question stops alerting. Live wiring stays with the
umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_UNANSWERED_AGE_HOURS = 72.0
STATES = {"open", "answered", "cancelled"}


@dataclass(frozen=True)
class NeedsDrewQuestion:
    ledger_id: str
    state: str = "open"
    age_hours: float = 4.0
    escalated: bool = False
    incident_closed: bool = False
    still_alerting: bool = True
    answered_by: str = ""


def validate(items) -> list:
    f = []
    open_ids = set()
    for q in items:
        p = f"{q.ledger_id}:"
        if q.state not in STATES:
            f.append(f"{p} unknown question state {q.state!r}")
        if q.age_hours < 0:
            f.append(f"{p} question age cannot be negative")
        if q.state == "open":
            if q.ledger_id in open_ids:
                f.append(f"{p} duplicate open question for ledger id")
            open_ids.add(q.ledger_id)
            if q.age_hours > MAX_UNANSWERED_AGE_HOURS and not q.escalated:
                f.append(
                    f"{p} unanswered {q.age_hours}h over {MAX_UNANSWERED_AGE_HOURS}h bound without escalation"
                )
        if q.state == "answered":
            if not q.answered_by:
                f.append(f"{p} answered question names no answerer")
            if not q.incident_closed:
                f.append(f"{p} answered question's incident is still open")
            if q.still_alerting:
                f.append(f"{p} answered question is still alerting")
        if q.state == "cancelled" and q.still_alerting:
            f.append(f"{p} cancelled question is still alerting")
    return f


def _self_check():
    assert validate([NeedsDrewQuestion("led-1")]) == []
    assert validate(
        [NeedsDrewQuestion("led-1", age_hours=200), NeedsDrewQuestion("led-1")]
    )
    print("needs_drew_question_age_guard self-check OK")


if __name__ == "__main__":
    _self_check()
