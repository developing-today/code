#!/usr/bin/env python3
"""Guard for the time-of-day window after-measure (code#14524).

The after window is the two weeks after the window-context change
merged; grouping uses the recorded window_class column. The peak-hour
background-traffic precondition is checked first: if peak traffic is
still ~nil the honest outcome is reporting that, not forcing a
before/after comparison out of noise.
"""

from __future__ import annotations

MIN_AFTER_DAYS = 14


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    days = record.get("after_window_days")
    if not isinstance(days, (int, float)) or days < MIN_AFTER_DAYS:
        findings.append("after window shorter than two weeks post-merge")
    if not record.get("before_snapshot_recorded"):
        findings.append("before snapshot (trailing 14d) not recorded")
    if record.get("grouping") != "window_class":
        findings.append("after measure not grouped by recorded window_class")
    if record.get("peak_precondition_checked") is not True:
        findings.append("peak-hour background-traffic precondition not checked first")
        return findings
    peak = record.get("peak_background_attempts")
    if isinstance(peak, (int, float)) and peak <= 4:
        if record.get("comparison_claimed"):
            findings.append(
                "before/after comparison claimed despite ~nil peak traffic (noise)"
            )
        if not record.get("nil_peak_reported"):
            findings.append("~nil peak traffic not honestly reported")
        return findings
    if record.get("comparison_claimed"):
        if record.get("median_cost_per_1m_peak") is None:
            findings.append("comparison without median cost per 1M tokens in peak")
        if record.get("failover_rate_compared") is not True:
            findings.append("comparison without failover-count check")
    return findings


def _self_check() -> None:
    nil_peak = {
        "after_window_days": 14,
        "before_snapshot_recorded": True,
        "grouping": "window_class",
        "peak_precondition_checked": True,
        "peak_background_attempts": 2,
        "nil_peak_reported": True,
    }
    assert evaluate(nil_peak) == []
    good = {
        "after_window_days": 21,
        "before_snapshot_recorded": True,
        "grouping": "window_class",
        "peak_precondition_checked": True,
        "peak_background_attempts": 400,
        "comparison_claimed": True,
        "median_cost_per_1m_peak": 0.5,
        "failover_rate_compared": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("burn_window_after_measure_guard self-check OK")


if __name__ == "__main__":
    _self_check()
