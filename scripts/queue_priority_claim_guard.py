#!/usr/bin/env python3
"""Guard the queue priority contract at claim time (code#23208).

The live queue kept rejecting priority 15 after the scale change that
was supposed to make it claimable: a producer/broker scale drift that
only shows up as stalled work. An in-range priority rejected by the
broker is scale drift, an out-of-range priority accepted is a contract
breach, and an expedite-band task claimed after lower-band work is an
ordering failure. Malformed priorities fail closed.
"""

PRIORITY_MIN = 1
PRIORITY_MAX = 999
EXPEDITE_MAX = 15


def evaluate(state):
    """Keys: priority, broker_accepted, claimed_after_lower_band,
    waiting_lower_band (int)."""
    priority = state.get("priority")
    if not isinstance(priority, int) or isinstance(priority, bool):
        return ["malformed-priority"]
    findings = []
    in_range = PRIORITY_MIN <= priority <= PRIORITY_MAX
    if in_range and not state.get("broker_accepted"):
        findings.append("in-range-priority-rejected-scale-drift")
    if not in_range and state.get("broker_accepted"):
        findings.append("out-of-range-priority-accepted")
    if not in_range and not state.get("broker_accepted"):
        findings.append("priority-out-of-range")
    if (
        priority <= EXPEDITE_MAX
        and state.get("claimed_after_lower_band")
        and (state.get("waiting_lower_band") or 0) > 0
    ):
        findings.append("expedite-claimed-after-lower-band")
    return findings


def _self_check():
    base = {
        "priority": 15,
        "broker_accepted": True,
        "claimed_after_lower_band": False,
        "waiting_lower_band": 0,
    }
    assert evaluate(base) == []
    assert evaluate({**base, "broker_accepted": False}) == [
        "in-range-priority-rejected-scale-drift"
    ]
    print("queue_priority_claim_guard self-check ok")


if __name__ == "__main__":
    _self_check()
