#!/usr/bin/env python3
"""Fail-closed conductor-identity checks (#16840).

The conductor must claim/bind queue work only under its own enrolled
identity. Resolving a lane identity (oc-code-*, code-f) from the invoking
environment is never a substitute, and inventing a lane ID is refused.
Repeated withheld cycles escalate instead of silently looping.
"""

from __future__ import annotations

from typing import Any, Iterable


def assess_conductor_identity(
    *,
    resolved_identity: str | None,
    expected_identity: str = "fleet-conductor",
    enrolled: bool,
    profile_matches: bool,
    lane_identities: Iterable[str] = (),
    withheld_cycles: int = 0,
    escalate_after: int = 3,
) -> dict[str, Any]:
    findings: list[str] = []
    notes: list[str] = []
    lanes = set(lane_identities)

    if not expected_identity or expected_identity in lanes:
        findings.append("expected_identity_is_a_lane_identity")
    if not resolved_identity:
        findings.append("no_identity_resolved")
    elif resolved_identity in lanes:
        findings.append(f"resolved_lane_identity:{resolved_identity}")
    elif resolved_identity != expected_identity:
        findings.append(f"unexpected_identity:{resolved_identity}")
    if not enrolled:
        findings.append("conductor_identity_not_enrolled")
    if not profile_matches:
        findings.append("scheduled_task_not_under_conductor_profile")
    if withheld_cycles < 0 or escalate_after <= 0:
        findings.append("invalid_withheld_cycle_bounds")
    elif withheld_cycles >= escalate_after:
        findings.append("dispatch_withheld_repeatedly_escalate")
    elif withheld_cycles:
        notes.append(f"dispatch_withheld_cycles:{withheld_cycles}")

    may_dispatch = not findings
    return {
        "status": "ready" if may_dispatch else "blocked",
        "may_claim_or_bind": may_dispatch,
        "findings": sorted(set(findings)),
        "notes": notes,
    }


def _self_check() -> None:
    ok = assess_conductor_identity(
        resolved_identity="fleet-conductor",
        enrolled=True,
        profile_matches=True,
        lane_identities=["oc-code-06", "code-f"],
    )
    assert ok["status"] == "ready", ok
    print("conductor_identity_guard self-check ok")


if __name__ == "__main__":
    _self_check()
