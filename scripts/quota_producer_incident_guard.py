#!/usr/bin/env python3
"""Quota-producer watchdog incident guard (#12200).

The meta quota producer escalated as failure class "unknown" with
detail "subscription_quota object missing" after every repair rung
was spent. This pure core pins the incident contract: a missing
subscription_quota object is its own named class (never "unknown"),
escalation requires the consecutive-failure threshold AND exhausted
rungs, a recovery closes the incident, and a repeat escalation for
the same open incident is a duplicate, not a new incident.
"""

ESCALATE_AFTER = 7


def classify(detail):
    """Name the failure class from the producer detail string."""
    if not isinstance(detail, str) or not detail.strip():
        return "unknown"
    text = detail.lower()
    if "subscription_quota object missing" in text:
        return "quota-object-missing"
    if "econnrefused" in text or "unreachable" in text:
        return "producer-unreachable"
    if "401" in text or "403" in text or "unauthorized" in text:
        return "auth-rejected"
    if "429" in text or "rate" in text:
        return "rate-limited"
    return "unknown"


def should_escalate(consecutive_failures, rungs_exhausted, incident_open):
    """Escalate once: threshold met, rungs spent, no open incident."""
    if incident_open:
        return False
    if not rungs_exhausted:
        return False
    if isinstance(consecutive_failures, bool) or not isinstance(
            consecutive_failures, int):
        return False
    return consecutive_failures >= ESCALATE_AFTER


def next_state(state, recovered):
    """Incident state transition; recovery always closes."""
    if recovered:
        return "closed"
    return state if state in ("open", "closed") else "open"


def _self_check():
    assert classify("subscription_quota object missing") == \
        "quota-object-missing"
    assert classify("CDP unreachable: ECONNREFUSED") == \
        "producer-unreachable"
    assert should_escalate(7, True, False)
    assert not should_escalate(7, True, True)
    assert not should_escalate(6, True, False)
    assert next_state("open", True) == "closed"
    print("quota_producer_incident_guard: self-check ok")


if __name__ == "__main__":
    _self_check()
