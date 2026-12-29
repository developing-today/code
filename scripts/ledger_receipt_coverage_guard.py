#!/usr/bin/env python3
"""Guard core for #26732: continuation-ledger receipt coverage.

When a ledger issue approaches GitHub's 2500-comment ceiling, receipts
move to a continuation issue. Coverage must stay exact across the move:
every expected item receipted once, nothing extra, and the ceiling
headroom named before posting blocks.
"""

from __future__ import annotations

CEILING = 2500
HEADROOM_FLOOR = 100


def evaluate(expected, receipts, comment_count, ceiling=CEILING):
    findings = []
    expected_set = set(expected)
    counts = {}
    for receipt in receipts:
        counts[receipt] = counts.get(receipt, 0) + 1
    for item in sorted(expected_set - set(counts)):
        findings.append({"code": "missing-receipt", "item": item})
    for item in sorted(set(counts) - expected_set):
        findings.append({"code": "extra-receipt", "item": item})
    for item in sorted(i for i, c in counts.items() if c > 1):
        findings.append({"code": "duplicate-receipt", "item": item})
    if comment_count >= ceiling:
        findings.append({"code": "ceiling-exceeded", "item": None})
    elif ceiling - comment_count < HEADROOM_FLOOR:
        findings.append({"code": "ceiling-headroom-low", "item": None})
    return findings


def _self_check():
    assert evaluate(["a", "b"], ["a", "b"], 10) == []
    assert {f["code"] for f in evaluate(["a"], [], 2495)} == {
        "missing-receipt",
        "ceiling-headroom-low",
    }
    print("ledger_receipt_coverage_guard self-check ok")


if __name__ == "__main__":
    _self_check()
