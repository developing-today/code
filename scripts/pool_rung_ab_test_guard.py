#!/usr/bin/env python3
"""Pool rung A/B test guard (#9563).

A pool flag earns a config change only via the controlled
test mechanism (#1342) and the steward PR path: same door,
same window, both halves reported (a rung effect is not a
time-of-window artifact), reliability at parity within the
declared bound, throughput and intelligence deltas both
stated, plan cost identical or named, workhorse-class tasks
only.  Pure decision core; the live A/B stays with the
umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class RungTest:
    test_id: str
    via_controlled_test_mechanism: bool = True
    via_steward_pr_path: bool = True
    same_door: bool = True
    same_window: bool = True
    both_halves_reported: bool = True
    candidate_success_pct: float = 99.7
    incumbent_success_pct: float = 99.8
    reliability_bound_pct: float = 0.5
    throughput_ratio: float = 1.5
    intelligence_delta_stated: bool = True
    plan_cost_named: bool = True
    workhorse_class_only: bool = True


def validate(tests) -> list:
    findings = []
    for t in tests:
        if not t.via_controlled_test_mechanism:
            findings.append(
                f"{t.test_id}: config change only via the controlled-test mechanism (#1342)"
            )
        if not t.via_steward_pr_path:
            findings.append(f"{t.test_id}: seat change lands via the steward PR path")
        if not t.same_door or not t.same_window:
            findings.append(f"{t.test_id}: comparison is same door, same window")
        if not t.both_halves_reported:
            findings.append(
                f"{t.test_id}: both window halves reported, not a time-of-window artifact"
            )
        if t.incumbent_success_pct - t.candidate_success_pct > t.reliability_bound_pct:
            findings.append(
                f"{t.test_id}: candidate reliability {t.candidate_success_pct}% is below parity bound vs {t.incumbent_success_pct}%"
            )
        if t.throughput_ratio <= 1.0:
            findings.append(
                f"{t.test_id}: throughput claim needs a measured ratio above 1.0, got {t.throughput_ratio}"
            )
        if not t.intelligence_delta_stated:
            findings.append(
                f"{t.test_id}: intelligence delta stated alongside throughput"
            )
        if not t.plan_cost_named:
            findings.append(f"{t.test_id}: plan cost identical or named")
        if not t.workhorse_class_only:
            findings.append(f"{t.test_id}: test runs on workhorse-class tasks only")
    return findings


def _self_check() -> None:
    assert validate([RungTest("t1")]) == []
    assert validate([RungTest("t2", candidate_success_pct=98.0)])
    print("pool_rung_ab_test_guard self-check ok")


if __name__ == "__main__":
    _self_check()
