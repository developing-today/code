#!/usr/bin/env python3
"""Guard: meta quota producer incident recovery (#12200).

A failing quota producer with unknown cause must not auto-close on a
single success: recovery needs consecutive successes, unknown cause
escalates, and stale readings are labelled, never presented as fresh.
"""

import sys

MIN_CONSECUTIVE_SUCCESSES = 3
MAX_READING_AGE_S = 3600


def evaluate(record):
    findings = []
    if record.get("incident_open") and record.get("cause") in (None, "unknown"):
        if not record.get("escalated"):
            findings.append("quota producer failing, cause unknown, not escalated")
    if record.get("incident_closed"):
        succ = record.get("consecutive_successes", 0)
        if succ < MIN_CONSECUTIVE_SUCCESSES:
            findings.append(
                f"incident closed after {succ} successes (< {MIN_CONSECUTIVE_SUCCESSES})"
            )
    age = record.get("reading_age_s")
    if age is not None and age > MAX_READING_AGE_S and not record.get("labelled_stale"):
        findings.append(f"quota reading {age}s old presented as fresh")
    if record.get("producer_failing") and record.get("quota_reported_healthy"):
        findings.append("quota reported healthy while producer failing")
    if record.get("incident_open") and not record.get("last_success_at"):
        findings.append("open incident with no recorded last success")
    return findings


def _self_check():
    assert evaluate({"incident_closed": True, "consecutive_successes": 5}) == []
    assert evaluate({"incident_open": True, "cause": "unknown"}) != []
    print("quota_producer_recovery_guard self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
