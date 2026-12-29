#!/usr/bin/env python3
"""needs-drew answer-close guard (#8605).

When a needs-drew question is answered, the open alert incident for
key needs-drew:<ledgerId> must close in the same answer path, not
accumulate on the board. Core rules: answer success closes by key,
double answer is idempotent, cancel-without-answer closes or is
named unhandled, a failed close surfaces (never swallowed), and
the incident key is exactly needs-drew:<ledgerId>. Pure core; live
aggregator wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class AnswerClose:
    ledger_id: str
    incident_key: str = ""
    answered: bool = False
    cancelled_without_answer: bool = False
    close_attempted: bool = False
    close_succeeded: bool = False
    close_failure_surfaced: bool = False
    double_answer_idempotent: bool = False
    cancel_path_named: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for a in items:
        if a.ledger_id in seen:
            f.append(f"{a.ledger_id}: duplicate ledger id")
        seen.add(a.ledger_id)
        if a.incident_key != f"needs-drew:{a.ledger_id}":
            f.append(f"{a.ledger_id}: incident key must be needs-drew:<ledgerId>")
        if a.answered and not a.close_attempted:
            f.append(
                f"{a.ledger_id}: answered question must attempt incident close in answer path"
            )
        if (
            a.answered
            and a.close_attempted
            and not a.close_succeeded
            and not a.close_failure_surfaced
        ):
            f.append(
                f"{a.ledger_id}: failed incident close must surface, not be swallowed"
            )
        if a.answered and not a.double_answer_idempotent:
            f.append(f"{a.ledger_id}: double answer must be idempotent")
        if a.cancelled_without_answer and not (
            a.close_succeeded or a.cancel_path_named
        ):
            f.append(
                f"{a.ledger_id}: cancel without answer must close incident or name the gap"
            )
    return f


def _sound():
    return AnswerClose(
        "q1", "needs-drew:q1", True, False, True, True, False, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([AnswerClose("q2")])
    print("needs_drew_answer_close_guard self-check OK")


if __name__ == "__main__":
    _self_check()
