#!/usr/bin/env python3
"""Guard for #9196: PM Stack & Fleet orchestration design mill.

Both design tracks are preserved in full; a completed design pass is
not a completed implementation epic; urgency and importance stay
separate; boosts expire to re-triage; ordering is a stable total
order with deterministic ties; the Project projection has one writer.
"""

from __future__ import annotations

TRACKS = ("track_a_priority_dispatch", "track_b_lifecycle")


def audit(record: dict) -> list[str]:
    findings: list[str] = []
    tracks = record.get("tracks") or {}
    for t in TRACKS:
        if not tracks.get(t, {}).get("preserved"):
            findings.append(f"{t}: not preserved in full")
        if tracks.get(t, {}).get("design_complete") and not tracks.get(t, {}).get(
            "implementation_children"
        ):
            findings.append(f"{t}: design complete but no implementation children")
    if record.get("epic_closed_on_design_pass"):
        findings.append("epic closed on design pass — implementation gates still open")
    if record.get("urgency_importance_merged"):
        findings.append("urgency and importance merged into one score")
    for boost in record.get("boosts") or []:
        if not boost.get("expiry"):
            findings.append(f"boost {boost.get('name', '?')}: no expiry-to-retriage")
    order = record.get("ordering") or {}
    if not order.get("stable_total_order"):
        findings.append("ordering: no stable total order declared")
    if not order.get("deterministic_ties"):
        findings.append("ordering: ties are not deterministic")
    if not order.get("band_hysteresis"):
        findings.append("ordering: no band hysteresis / boundary resistance")
    proj = record.get("projection") or {}
    if proj.get("writers") != 1:
        findings.append("projection: Project view must have exactly one writer")
    if not proj.get("authenticated_label_normalization"):
        findings.append("projection: label->score normalization is not authenticated")
    for child in record.get("implementation_children") or []:
        if not child.get("linked") or not child.get("testable_gate"):
            findings.append(
                f"child #{child.get('number', '?')}: not linked with a testable gate"
            )
        blocker = child.get("blocker")
        next_action = child.get("next_action")
        if child.get("landed") is not True and not (
            isinstance(blocker, str)
            and blocker.strip()
            and isinstance(next_action, str)
            and next_action.strip()
        ):
            findings.append(
                f"child #{child.get('number', '?')}: must be landed or have a named blocker and next action"
            )
    return findings


def _self_check() -> None:
    good = {
        "tracks": {
            t: {
                "preserved": True,
                "design_complete": True,
                "implementation_children": [1],
            }
            for t in TRACKS
        },
        "boosts": [{"name": "deadline", "expiry": "2027-01-01"}],
        "ordering": {
            "stable_total_order": True,
            "deterministic_ties": True,
            "band_hysteresis": True,
        },
        "projection": {"writers": 1, "authenticated_label_normalization": True},
        "implementation_children": [
            {
                "number": 1,
                "linked": True,
                "testable_gate": "tests pass",
                "landed": True,
            }
        ],
    }
    assert audit(good) == [], audit(good)
    print("pm_orchestration_mill_guard self-check OK")


if __name__ == "__main__":
    _self_check()
