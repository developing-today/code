#!/usr/bin/env python3
"""Pending-questions ledger: one ledger, every asked item recorded, statuses accounted, mirror present.

Bounded guard slice for developing-today/code#8831 (lane PA,
2026-12-24). validate(record) returns named findings; an empty list
means the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v == 1


def _ok_1(v):
    return isinstance(v, (list, tuple, set)) and set(v) <= {
        "answered",
        "asked",
        "pending",
        "dropped",
    }


def _ok_2(v):
    return v is True


def _ok_3(v):
    return v is True


def _ok_4(v):
    return v is True


def _ok_5(v):
    return v is True


def _ok_6(v):
    return v is True


def _ok_7(v):
    return bool(v)


def validate(record):
    findings = []
    if not _ok_0(record.get("ledger_count")):
        findings.append("exactly one pending-questions ledger")
    if not _ok_1(record.get("statuses")):
        findings.append("every item has a known status")
    if not _ok_2(record.get("counts_sum_to_total")):
        findings.append("status counts sum to the ledger total")
    if not _ok_3(record.get("answered_have_evidence")):
        findings.append("answered items record evidence")
    if not _ok_4(record.get("asked_in_ledger")):
        findings.append("nothing asked is lost outside the ledger")
    if not _ok_5(record.get("mirror_present")):
        findings.append("Outstanding Questions mirror present")
    if not _ok_6(record.get("hourly_job")):
        findings.append("hourly pending-questions job works the ledger")
    if not _ok_7(record.get("consumers_named")):
        findings.append("decisions page / answerable pushes named as consumers")
    return findings


GOOD = {
    "ledger_count": 1,
    "statuses": ["answered", "asked", "pending", "dropped"],
    "counts_sum_to_total": True,
    "answered_have_evidence": True,
    "asked_in_ledger": True,
    "mirror_present": True,
    "hourly_job": True,
    "consumers_named": ["decisions page", "answerable pushes"],
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("pending_questions_ledger_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
