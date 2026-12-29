#!/usr/bin/env python3
"""Egress admission / degraded-link guard (developing-today/code#8408).

Policy core for the egress operating controls: separately measured
ingress/egress, optional bulk held at monthly budget thresholds,
provider hard-wall margin including lag and in-flight work, deferrable
jobs paused at 95%, stale/missing metrics never imply safe admission,
critical classes always preserved, explicit operator override,
idempotent pause/resume, no automatic destructive deletion and no
unrestricted paid overage. Enforcement wiring stays with the umbrella.
"""

from __future__ import annotations

PRESERVED = {
    "health",
    "security",
    "control-plane",
    "interactive-recovery",
    "sole-backup",
}


def admission_decision(state: dict) -> dict:
    """Return {admit_bulk, pause_deferrable, reasons} for a meter state."""
    reasons: list[str] = []
    if state.get("metrics_stale") or state.get("egress_used_gb") is None:
        return {
            "admit_bulk": False,
            "pause_deferrable": True,
            "reasons": [
                "metrics stale/missing: fail closed, never imply safe admission"
            ],
        }
    budget = state.get("monthly_budget_gb") or 0
    used = state["egress_used_gb"]
    inflight = state.get("inflight_gb", 0) + state.get("lag_gb", 0)
    hard_wall = state.get("provider_hard_wall_gb") or budget
    fraction = (used + inflight) / budget if budget else 1.0
    admit, pause = True, False
    if used + inflight >= hard_wall:
        admit, pause = False, True
        reasons.append("projected use incl. lag/in-flight reaches provider hard wall")
    elif fraction >= 0.95:
        admit, pause = False, True
        reasons.append(
            ">=95% of monthly budget: pause deferrable jobs, hold optional bulk"
        )
    elif fraction >= (state.get("bulk_hold_fraction") or 0.8):
        admit = False
        reasons.append("bulk-hold threshold reached: optional bulk held")
    if state.get("link_degraded"):
        admit = False
        reasons.append("degraded link: bulk held, preserved classes keep priority")
    if state.get("operator_override"):
        if not state.get("override_reason"):
            reasons.append("operator override without a recorded reason is refused")
        else:
            admit, pause = True, False
            reasons.append(f"explicit operator override: {state['override_reason']}")
    return {"admit_bulk": admit, "pause_deferrable": pause, "reasons": reasons}


def audit_controls(controls: dict) -> list[str]:
    findings: list[str] = []
    if not controls.get("separate_ingress_egress_meters"):
        findings.append("ingress and egress must be measured separately")
    preserved = set(controls.get("preserved_classes") or [])
    missing = PRESERVED - preserved
    if missing:
        findings.append(f"preserved classes missing: {sorted(missing)}")
    if controls.get("automatic_deletion"):
        findings.append("no automatic destructive deletion to meet budget")
    if controls.get("unrestricted_paid_overage"):
        findings.append("no unrestricted paid overage")
    if not controls.get("idempotent_pause_resume"):
        findings.append("pause/resume must be idempotent")
    if not controls.get("degraded_link_plan"):
        findings.append("declare the degraded-link (fallback) priority plan")
    return findings


def _self_check() -> None:
    base = {
        "monthly_budget_gb": 1000,
        "provider_hard_wall_gb": 1100,
        "egress_used_gb": 100,
    }
    assert admission_decision(base)["admit_bulk"] is True
    assert (
        admission_decision({**base, "egress_used_gb": 960})["pause_deferrable"] is True
    )
    assert admission_decision({"metrics_stale": True})["admit_bulk"] is False
    print("egress_admission_guard self-check OK")


if __name__ == "__main__":
    _self_check()
