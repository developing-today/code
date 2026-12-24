#!/usr/bin/env python3
"""Guard: fleet-conductor enrolled identity freshness (#16840).

A conductor without its own enrolled identity withholds dispatch every
cycle. This guard names that state instead of letting cycles silently
withhold: enrollment must exist, its credential must be unexpired, the
heartbeat must be fresh, and withheld cycles must be attributed.
"""

import sys

MAX_HEARTBEAT_AGE_S = 900
MAX_WITHHELD_CYCLES = 3


def evaluate(record):
    findings = []
    if not record.get("enrolled_identity"):
        findings.append("conductor has no enrolled identity of its own")
    if record.get("credential_expired"):
        findings.append("enrolled credential is expired")
    age = record.get("heartbeat_age_s")
    if age is None:
        findings.append("conductor heartbeat age unknown")
    elif age > MAX_HEARTBEAT_AGE_S:
        findings.append(f"conductor heartbeat stale: {age}s > {MAX_HEARTBEAT_AGE_S}s")
    withheld = record.get("withheld_cycles", 0)
    if withheld > MAX_WITHHELD_CYCLES:
        findings.append(
            f"dispatch withheld {withheld} cycles (> {MAX_WITHHELD_CYCLES})"
        )
    if withheld and not record.get("withhold_reason"):
        findings.append("withheld cycles without a named reason")
    if record.get("borrowed_identity"):
        findings.append("conductor dispatching under a borrowed identity")
    return findings


def _self_check():
    ok = {
        "enrolled_identity": "conductor-amd6",
        "heartbeat_age_s": 60,
        "withheld_cycles": 0,
    }
    assert evaluate(ok) == []
    assert evaluate({}) != []
    print("conductor_enrollment_freshness_guard self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
