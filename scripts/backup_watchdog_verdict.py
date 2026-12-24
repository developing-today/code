#!/usr/bin/env python3
"""Sandbox backup watchdog verdict classifier (code#16304).

A timer reporting ok while its effect leg fails is a finding, not health.
Retired legs (timers deliberately disabled in the backup cutover) must be
scored retired, not FAILED forever; a sparse capture (<50% of previous
file count) is its own failure shape, distinct from a stalled cycle.
"""

from __future__ import annotations

SPARSE_RATIO = 0.5


def classify_leg(
    name,
    timer_enabled,
    retired,
    newest_files=None,
    previous_files=None,
    cycle_age_s=None,
    stall_bound_s=None,
):
    if retired:
        if timer_enabled:
            return {
                "leg": name,
                "verdict": "finding",
                "reason": "retired leg's timer resurrected by restore",
            }
        return {"leg": name, "verdict": "retired", "reason": "deliberately disabled"}
    if not timer_enabled:
        return {
            "leg": name,
            "verdict": "failed",
            "reason": "timer disabled, leg not retired",
        }
    if newest_files is not None and previous_files:
        if newest_files < SPARSE_RATIO * previous_files:
            return {
                "leg": name,
                "verdict": "failed",
                "reason": f"sparse capture {newest_files} vs previous {previous_files}",
            }
    if cycle_age_s is not None and stall_bound_s is not None:
        if cycle_age_s > stall_bound_s:
            return {
                "leg": name,
                "verdict": "failed",
                "reason": f"cycle age {cycle_age_s}s over bound {stall_bound_s}s",
            }
    return {"leg": name, "verdict": "ok", "reason": "effect leg healthy"}


def overall(legs):
    verdicts = [l["verdict"] for l in legs]
    if "failed" in verdicts:
        return "FAILED"
    if "finding" in verdicts:
        return "FINDING"
    return "OK"


def _self_check():
    legs = [
        classify_leg("state", True, False, 58, 4260),
        classify_leg("home", False, True),
    ]
    assert overall(legs) == "FAILED" and legs[1]["verdict"] == "retired"
    print("backup_watchdog_verdict self-check ok")


if __name__ == "__main__":
    _self_check()
