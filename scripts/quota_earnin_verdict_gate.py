#!/usr/bin/env python3
"""Quota day-type/spike-day earn-in verdict gate (#19433, follow-on of #13259).

An adjustment (day_type, spike_day) is promoted to the published forecast
only when its shadow earn-in verdict is `beats` on enough paired true
positives, after at least two more weeks of shadow accrual since the first
run. spike_day additionally needs at least 5 paired true positives before
it can be judged at all -- zero spike records is "cannot judge", never a
pass. Promotion is a named methodology version with a change-log entry;
anything else leaves the published forecast unadjusted.
"""

from __future__ import annotations

MIN_ACCRUAL_DAYS = 14  # "at least two more weeks of shadow records"
MIN_PAIRED_TP = 30  # below this a median comparison is noise
MIN_SPIKE_PAIRED_TP = 5  # acceptance floor for spike_day specifically
ADJUSTMENTS = ("day_type", "spike_day")


def rerun_due(days_since_first_run: float, periods_reset: int) -> dict:
    """Wake condition for the standing re-check."""
    due = days_since_first_run >= MIN_ACCRUAL_DAYS and periods_reset >= 2
    return {
        "due": due,
        "days_since_first_run": days_since_first_run,
        "periods_reset": periods_reset,
        "reason": "accrual window met" if due else "shadow accrual window not yet met",
    }


def verdict(
    adjustment: str,
    paired_tp: int,
    median_wall_error_adjusted: float | None,
    median_wall_error_unadjusted: float | None,
) -> dict:
    """Per-adjustment earn-in verdict from paired true positives only."""
    if adjustment not in ADJUSTMENTS:
        return {"adjustment": adjustment, "verdict": "unknown_adjustment"}
    floor = MIN_SPIKE_PAIRED_TP if adjustment == "spike_day" else MIN_PAIRED_TP
    if paired_tp < floor:
        return {
            "adjustment": adjustment,
            "verdict": "cannot_judge",
            "paired_tp": paired_tp,
            "floor": floor,
            "reason": "insufficient paired true positives",
        }
    if median_wall_error_adjusted is None or median_wall_error_unadjusted is None:
        return {
            "adjustment": adjustment,
            "verdict": "cannot_judge",
            "paired_tp": paired_tp,
            "reason": "missing median wall error",
        }
    beats = median_wall_error_adjusted < median_wall_error_unadjusted
    return {
        "adjustment": adjustment,
        "verdict": "beats" if beats else "does_not_beat",
        "paired_tp": paired_tp,
        "median_wall_error_adjusted": median_wall_error_adjusted,
        "median_wall_error_unadjusted": median_wall_error_unadjusted,
    }


def promotion(
    verdicts: list[dict], methodology_version: str | None, changelog_entry: bool
) -> dict:
    """Promote exactly the `beats` adjustments, as a named methodology."""
    winners = [v["adjustment"] for v in verdicts if v.get("verdict") == "beats"]
    if not winners:
        return {
            "action": "keep_unadjusted",
            "promote": [],
            "reason": "no adjustment reached beats",
        }
    if not methodology_version or not changelog_entry:
        return {
            "action": "blocked",
            "promote": winners,
            "reason": "promotion requires a named methodology version "
            "and a methodology-change log entry",
        }
    return {
        "action": "promote",
        "promote": winners,
        "methodology_version": methodology_version,
    }


def main() -> int:
    assert rerun_due(21, 3)["due"] and not rerun_due(9, 3)["due"]
    # First run (#19429): day_type 199.3 vs 194.6 over 58 paired TP.
    assert verdict("day_type", 58, 199.3, 194.6)["verdict"] == "does_not_beat"
    assert verdict("spike_day", 0, None, None)["verdict"] == "cannot_judge"
    assert (
        promotion([verdict("day_type", 58, 199.3, 194.6)], "v2", True)["action"]
        == "keep_unadjusted"
    )
    win = verdict("spike_day", 6, 100.0, 120.0)
    assert promotion([win], None, False)["action"] == "blocked"
    assert promotion([win], "quota-methodology-2026-12", True)["action"] == "promote"
    print("quota_earnin_verdict_gate: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
