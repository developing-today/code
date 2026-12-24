#!/usr/bin/env python3
"""pm-core consolidation policy core (#8570).

Phase 3 merges aggregator, quota-gatherer, fleet-feed-collector
and projector into one pm-core service; pm-dispatch stays a
separate process (public via tunnel, different trust surface).
Timers become internal schedules, the projector projection DB
stays disposable, and post-consolidation reads are in-process --
a lingering HTTP hop to a separate projector means the merge
did not happen.  Pure decision core; service wiring stays with
the umbrella.
"""

from __future__ import annotations

MERGED = ("aggregator", "quota-gatherer", "fleet-feed-collector", "projector")
SEPARATE = ("pm-dispatch",)


def audit(plan: dict) -> list:
    """Return findings for a consolidation plan dict."""
    findings = []
    members = plan.get("members", [])
    for name in MERGED:
        if name not in members:
            findings.append(f"missing merged component: {name}")
    for name in SEPARATE:
        if name in members:
            findings.append(f"{name} must stay separate, not merged")
    if plan.get("processes", 1) != 1:
        findings.append("pm-core is one process")
    if plan.get("timers") == "external":
        findings.append("gatherer/collector timers become internal schedules")
    if not plan.get("projector_db_disposable", False):
        findings.append("projector projection DB must stay disposable")
    if plan.get("projector_read") == "http":
        findings.append("post-consolidation projector reads are in-process")
    if not plan.get("rollback"):
        findings.append("rollback to separate processes must be declared")
    return findings


def may_cutover(plan: dict) -> tuple:
    findings = audit(plan)
    return (not findings), findings


def _self_check() -> None:
    good = {
        "members": list(MERGED),
        "processes": 1,
        "timers": "internal",
        "projector_db_disposable": True,
        "projector_read": "in-process",
        "rollback": "redeploy separate units",
    }
    assert may_cutover(good)[0]
    bad = dict(good, members=list(MERGED) + ["pm-dispatch"])
    assert not may_cutover(bad)[0]
    print("pm_core_consolidation_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
