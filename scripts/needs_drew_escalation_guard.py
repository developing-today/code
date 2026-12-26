#!/usr/bin/env python3
"""needs-drew escalation guard (#8605).

An unanswered question incident must escalate on age, never sit silent,
and re-asking the same question must dedupe onto the open incident
instead of spawning a second one.
"""

ESCALATE_AFTER_S = 86400
CRITICAL_AFTER_S = 259200


def evaluate(*, answered, age_s, duplicate_open_incidents, closed_readback):
    findings = []
    if duplicate_open_incidents > 1:
        findings.append(
            f"duplicate-incidents: {duplicate_open_incidents} open incidents for one question"
        )
    if answered:
        if not closed_readback:
            findings.append(
                "answered-not-closed: answer recorded but incident close not read back"
            )
        return findings
    if age_s is None:
        findings.append("age-unknown: unanswered incident without a created timestamp")
    elif age_s > CRITICAL_AFTER_S:
        findings.append(
            "unanswered-critical: >3d without an answer; escalate to Drewry directly"
        )
    elif age_s > ESCALATE_AFTER_S:
        findings.append(
            "unanswered-escalate: >1d without an answer; re-surface once, deduped"
        )
    return findings


def _self_check():
    assert (
        evaluate(
            answered=True, age_s=10, duplicate_open_incidents=1, closed_readback=True
        )
        == []
    )
    assert evaluate(
        answered=False, age_s=90000, duplicate_open_incidents=1, closed_readback=False
    )
    print("needs_drew_escalation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
