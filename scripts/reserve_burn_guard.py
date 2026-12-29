#!/usr/bin/env python3
"""Fail-closed final-reserve burn checks (#8925).

The alternate final reserve burned +16pp of weekly quota in ~1h with no
attribution. Drawing on a final reserve requires named attribution and
steward approval; unattributed or over-rate burn halts and escalates
instead of being discovered after the reserve is gone.
"""

from __future__ import annotations

from typing import Any


def assess_reserve_burn(
    *,
    burn_pp_per_hour: float,
    attributed_to: str | None,
    reserve_remaining_pp: float,
    steward_approved: bool,
    is_final_reserve: bool = True,
    max_pp_per_hour: float = 2.0,
) -> dict[str, Any]:
    findings: list[str] = []
    if burn_pp_per_hour < 0 or reserve_remaining_pp < 0 or max_pp_per_hour <= 0:
        findings.append("invalid_burn_bounds")
    if burn_pp_per_hour > max_pp_per_hour:
        findings.append("burn_rate_above_bound")
    if is_final_reserve and burn_pp_per_hour > 0:
        if not attributed_to:
            findings.append("final_reserve_burn_unattributed")
        if not steward_approved:
            findings.append("final_reserve_draw_without_steward_approval")
    if reserve_remaining_pp <= 0 and burn_pp_per_hour > 0:
        findings.append("reserve_exhausted_still_burning")
    halt = bool(findings)
    return {
        "status": "blocked" if halt else "ready",
        "halt_and_escalate": halt,
        "findings": sorted(set(findings)),
    }


def _self_check() -> None:
    ok = assess_reserve_burn(
        burn_pp_per_hour=0.5,
        attributed_to="steward-run-316",
        reserve_remaining_pp=20.0,
        steward_approved=True,
    )
    assert ok["status"] == "ready", ok
    print("reserve_burn_guard self-check ok")


if __name__ == "__main__":
    _self_check()
