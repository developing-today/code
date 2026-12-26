#!/usr/bin/env python3
"""id e2e nightly staleness guard (#30724).

The id e2e nightly failed on schedule from 2026-12-20 through
2026-12-23 (run 51609089593) before a track was filed: a scheduled
workflow can be red for days while push-triggered CI stays green.
This guard pins when a scheduled failure must have an open track and
an escalation, so nightly redness cannot age silently.
"""

import sys

MAX_SUCCESS_AGE_HOURS = 48
ESCALATE_AFTER_FAILURES = 3


def findings(record):
    """Return contract violations for one scheduled-workflow health record."""
    out = []
    if not isinstance(record, dict):
        return ["nightly record is not an object"]
    workflow = record.get("workflow")
    if not isinstance(workflow, str) or not workflow.strip():
        out.append("workflow is unset: staleness cannot be attributed")
    age = record.get("last_success_age_hours")
    if not isinstance(age, (int, float)) or isinstance(age, bool) or age < 0:
        out.append(f"last_success_age_hours {age!r} is not a non-negative number")
        age = None
    failures = record.get("consecutive_failures")
    if not isinstance(failures, int) or isinstance(failures, bool) or failures < 0:
        out.append(f"consecutive_failures {failures!r} is not a non-negative integer")
        failures = None
    if (
        age is not None
        and age > MAX_SUCCESS_AGE_HOURS
        and record.get("track_open") is not True
    ):
        out.append(
            f"no success in {age}h (bound {MAX_SUCCESS_AGE_HOURS}h) and no open track: "
            "nightly redness is ageing silently"
        )
    if (
        failures is not None
        and failures >= ESCALATE_AFTER_FAILURES
        and record.get("escalated") is not True
    ):
        out.append(
            f"{failures} consecutive scheduled failures without escalation "
            f"(escalate at {ESCALATE_AFTER_FAILURES})"
        )
    if failures and not record.get("latest_run_url"):
        out.append("failing nightly without a latest run URL: evidence is not linkable")
    if record.get("conclusion") == "success" and failures:
        out.append("record claims success while consecutive_failures is nonzero")
    if record.get("healthy") is True and out:
        out.append("record was marked healthy despite staleness violations")
    return out


GOOD = {
    "workflow": "id e2e nightly",
    "last_success_age_hours": 12,
    "consecutive_failures": 0,
    "track_open": False,
    "escalated": False,
    "conclusion": "success",
    "healthy": True,
}


def self_check():
    assert findings(GOOD) == []
    assert findings(
        {
            **GOOD,
            "last_success_age_hours": 96,
            "conclusion": "failure",
            "healthy": False,
        }
    )
    assert findings(
        {**GOOD, "consecutive_failures": 4, "conclusion": "failure", "healthy": False}
    )
    assert findings({**GOOD, "consecutive_failures": 1, "conclusion": "success"})
    print("id_e2e_nightly_staleness_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
