#!/usr/bin/env python3
"""Fleet queue cutover evidence freshness guard (#30093).

The Fleet queue cutover evidence workflow fails on the legacy and d1
legs; the d1 refresh evidence was measured 586674s old while the
track waited on a missing secret. This guard pins the evidence
contract: stale evidence never reads as current, a missing secret is
named (never valued), and a success conclusion needs fresh evidence
on every leg.
"""

import sys

LEGS = {"legacy", "d1"}
DEFAULT_MAX_AGE_SECONDS = 86400


def findings(record):
    """Return contract violations for one cutover-evidence leg record."""
    out = []
    if not isinstance(record, dict):
        return ["evidence record is not an object"]
    leg = record.get("leg")
    if leg not in LEGS:
        out.append(f"evidence leg {leg!r} is not a known cutover leg")
    age = record.get("evidence_age_seconds")
    if not isinstance(age, (int, float)) or isinstance(age, bool) or age < 0:
        out.append(f"evidence_age_seconds {age!r} is not a non-negative number")
        age = None
    max_age = record.get("max_age_seconds", DEFAULT_MAX_AGE_SECONDS)
    if (
        not isinstance(max_age, (int, float))
        or isinstance(max_age, bool)
        or max_age <= 0
    ):
        out.append(f"max_age_seconds {max_age!r} is not a positive bound")
        max_age = None
    stale = age is not None and max_age is not None and age > max_age
    if stale:
        out.append(
            f"{leg} evidence is {int(age)}s old, past the {int(max_age)}s bound: "
            "stale evidence must not read as current"
        )
    secret = record.get("secret_name")
    if record.get("secret_present") is not True:
        label = secret if isinstance(secret, str) and secret else "unnamed secret"
        out.append(
            f"{leg} leg is blocked on missing {label} (named only, never valued)"
        )
    if record.get("conclusion") == "success" and out:
        out.append("leg concluded success despite stale or blocked evidence")
    return out


GOOD = {
    "leg": "d1",
    "evidence_age_seconds": 3600,
    "max_age_seconds": 86400,
    "secret_name": "TURSO_FLEET_QUEUE_RW_TOKEN",
    "secret_present": True,
    "conclusion": "success",
}


def self_check():
    assert findings(GOOD) == []
    assert findings({**GOOD, "evidence_age_seconds": 586674, "conclusion": "failure"})
    assert findings({**GOOD, "secret_present": False, "conclusion": "failure"})
    assert findings({**GOOD, "leg": "mystery", "conclusion": "failure"})
    print("queue_cutover_evidence_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
