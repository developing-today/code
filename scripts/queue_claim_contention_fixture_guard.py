#!/usr/bin/env python3
"""claim contention measured on disposable fixtures, managed latency qualified separately.

Bounded guard slice for developing-today/code#13602 (lane PT,
2026-12-24). validate(record) returns named findings; empty means
the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v is True


def _ok_1(v):
    return bool(v)


def _ok_2(v):
    return isinstance(v, (list, tuple, set)) and {1, 8, 16, 32} <= set(v)


def _ok_3(v):
    return isinstance(v, (int, float)) and v >= 2


def _ok_4(v):
    return v == 0


def _ok_5(v):
    return v == 0


def _ok_6(v):
    return v is True


def _ok_7(v):
    return v is True


def validate(record):
    findings = []
    if not _ok_0(record.get("fixture_disposable")):
        findings.append(
            "contention measured only on disposable fixtures, never production"
        )
    if not _ok_1(record.get("source_sha_pinned")):
        findings.append("claim predicate pinned at one source SHA")
    if not _ok_2(record.get("concurrency_levels")):
        findings.append("1/8/16/32 concurrent callers exercised")
    if not _ok_3(record.get("fixture_sizes")):
        findings.append("independent work measured at two stated fixture sizes")
    if not _ok_4(record.get("wrong_grants")):
        findings.append("zero wrong grants under contention")
    if not _ok_5(record.get("duplicate_grants")):
        findings.append("zero duplicate grants under contention")
    if not _ok_6(record.get("managed_latency_separate")):
        findings.append("managed latency qualified separately from embedded contention")
    if not _ok_7(record.get("partial_census_not_total")):
        findings.append("blocked/parked census never labelled total production size")
    return findings


GOOD = {
    "fixture_disposable": True,
    "source_sha_pinned": "10b0db798295",
    "concurrency_levels": [1, 8, 16, 32],
    "fixture_sizes": 2,
    "wrong_grants": 0,
    "duplicate_grants": 0,
    "managed_latency_separate": True,
    "partial_census_not_total": True,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("queue_claim_contention_fixture_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
