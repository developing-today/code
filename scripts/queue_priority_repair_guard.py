#!/usr/bin/env python3
"""Guard repair of queue tasks quarantined by priority validation (#23208).

Priority 15 is inside the current integer 1-999 contract, so a task
quarantined by the retired sparse scale must be repairable without
rewriting its priority or dropping its expedite label. Repair is only
complete when the task is claimable again and the retired-scale error
is gone; calling an in-range quarantine "unrepairable" is itself the
serving-path drift this issue tracks.
"""

PRIORITY_MIN = 1
PRIORITY_MAX = 999
EXPEDITE_MAX = 15
RETIRED_SCALE_ERROR = "not on the design scale"


def _is_priority(value):
    return isinstance(value, int) and not isinstance(value, bool)


def evaluate(state):
    """Keys: priority, quarantined, repair_verdict, repair_applied,
    priority_after, expedite_label_present, claimable_after_repair,
    last_error."""
    priority = state.get("priority")
    if not _is_priority(priority):
        return ["malformed-priority"]

    findings = []
    in_range = PRIORITY_MIN <= priority <= PRIORITY_MAX
    if not in_range:
        findings.append("priority-out-of-range")
    if (
        state.get("quarantined")
        and in_range
        and state.get("repair_verdict") != "repairable"
    ):
        findings.append("in-range-quarantine-not-repairable")
    if state.get("repair_applied") and not state.get("quarantined"):
        findings.append("repair-without-quarantine")
    if state.get("repair_applied"):
        if state.get("priority_after") != priority:
            findings.append("repair-mutated-priority")
        if priority <= EXPEDITE_MAX and not state.get("expedite_label_present"):
            findings.append("repair-dropped-expedite-label")
        if in_range and not state.get("claimable_after_repair"):
            findings.append("repair-did-not-restore-claimability")
        error = state.get("last_error")
        if isinstance(error, str) and RETIRED_SCALE_ERROR in error:
            findings.append("retired-scale-error-persists")
    return findings


def _self_check():
    base = {
        "priority": 15,
        "quarantined": True,
        "repair_verdict": "repairable",
        "repair_applied": True,
        "priority_after": 15,
        "expedite_label_present": True,
        "claimable_after_repair": True,
        "last_error": None,
    }
    assert evaluate(base) == []
    assert "in-range-quarantine-not-repairable" in evaluate(
        {**base, "repair_verdict": "unrepairable"}
    )
    print("queue_priority_repair_guard self-check ok")


if __name__ == "__main__":
    _self_check()
