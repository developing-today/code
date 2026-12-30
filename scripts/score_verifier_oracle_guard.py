#!/usr/bin/env python3
"""Score-verifier oracle status guard (#30740).

id-explorer deploy runs 51650751305/51651634753/51651740108 failed on
the score-verifier Oracle Ed25519 assertion: an unknown score id was
expected to answer 404 and answered 200 instead. This guard pins the
oracle-case contract so a status regression is named by case, and a
200 can never silently satisfy a negative case.
"""

import sys

CASES = {
    "known-valid": 200,
    "unknown-score": 404,
    "tampered-signature": 401,
    "malformed-payload": 400,
}


def findings(record):
    """Return contract violations for one oracle-case result record."""
    out = []
    if not isinstance(record, dict):
        return ["oracle record is not an object"]
    case = record.get("case")
    if case not in CASES:
        out.append(
            f"oracle case {case!r} is not a named case: failure cannot be routed"
        )
        return out
    expected = record.get("expected_status")
    if expected != CASES[case]:
        out.append(
            f"case {case} expects status {CASES[case]}, record asserts {expected!r}: "
            "the oracle expectation itself drifted"
        )
    actual = record.get("actual_status")
    if not isinstance(actual, int) or isinstance(actual, bool):
        out.append(
            f"case {case} actual_status {actual!r} is not an HTTP status integer"
        )
        return out
    if actual >= 500:
        out.append(
            f"case {case} answered {actual}: a server error never satisfies the oracle"
        )
    elif actual != CASES[case]:
        out.append(
            f"case {case} expected {CASES[case]} but answered {actual}"
            + (" (a 200 on a negative case leaks acceptance)" if actual == 200 else "")
        )
    if case == "known-valid" and record.get("signature_valid") is not True:
        out.append(
            "known-valid case without a verified signature is not a positive oracle"
        )
    if record.get("passed") is True and out:
        out.append("record was marked passed despite oracle violations")
    return out


GOOD = {
    "case": "unknown-score",
    "expected_status": 404,
    "actual_status": 404,
    "passed": True,
}


def self_check():
    assert findings(GOOD) == []
    assert findings({**GOOD, "actual_status": 200})
    assert findings({**GOOD, "expected_status": 200, "actual_status": 200})
    assert findings({**GOOD, "actual_status": 503})
    print("score_verifier_oracle_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
