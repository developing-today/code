#!/usr/bin/env python3
"""Quota forecasting core (#9572, C4).

A prediction system, not a vibe: exhaustion is predicted from a
named basis rate, expressed as a range in Drew's formats, complete
downtime is the intersection of per-pool walled windows, and every
prediction is scored against the outcome so accuracy is tracked
until it is actually good. A light week predicts a spike day; the
adjustment is explicit, never folded in silently.
"""


def exhaustion_hours(remaining_pct, rate_pct_per_hour, spike_factor=1.0):
    if rate_pct_per_hour <= 0:
        return None
    return remaining_pct / (rate_pct_per_hour * spike_factor)


def spike_factor(trailing_week_light_pct):
    """A week running ~10% light predicts a ~+20% spike day."""
    if trailing_week_light_pct >= 10:
        return 1.2
    if trailing_week_light_pct > 0:
        return 1.0 + trailing_week_light_pct / 50.0
    return 1.0


def format_range(low_h, high_h):
    if low_h is None or high_h is None:
        return "unknown"
    if high_h < 48:
        return f"between {low_h:.0f} and {high_h:.0f} hours from now"
    return f"{low_h / 24:.1f} to {high_h / 24:.1f} days"


def downtime_window(windows):
    """windows: [(start_h, end_h)] per pool; intersection or None."""
    if not windows:
        return None
    start = max(w[0] for w in windows)
    end = min(w[1] for w in windows)
    if end <= start:
        return None
    return (start, end)


def score_prediction(predicted_low_h, predicted_high_h, actual_h):
    hit = predicted_low_h <= actual_h <= predicted_high_h
    mid = (predicted_low_h + predicted_high_h) / 2
    return {
        "hit": hit,
        "error_h": actual_h - mid,
        "width_h": predicted_high_h - predicted_low_h,
    }


def accuracy(scores):
    if not scores:
        return {"n": 0, "hit_rate": None}
    return {
        "n": len(scores),
        "hit_rate": sum(1 for s in scores if s["hit"]) / len(scores),
        "mean_abs_error_h": sum(abs(s["error_h"]) for s in scores) / len(scores),
    }
