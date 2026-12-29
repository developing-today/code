#!/usr/bin/env python3
"""Fleet queue cutover secret gate guard (#30093).

A cutover-evidence run blocked on a missing Actions secret is
blocked, not failed-and-forgotten: the secret is named (never
valued), a provisioning owner is recorded, and evidence is not
certified until a fresh unblocked run passes. Pure core.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class SecretGate:
    workflow: str
    missing_secret: str = ""
    secret_value_present: bool = False
    provisioning_owner: str = ""
    reported_blocked: bool = False
    evidence_certified: bool = False
    fresh_unblocked_success: bool = False
    blocked_age_hours: float = 0.0
    escalated: bool = False


def validate(items) -> list:
    f = []
    for g in items:
        p = f"{g.workflow}:"
        if g.missing_secret and not g.reported_blocked:
            f.append(
                f"{p} missing secret {g.missing_secret} must be reported as blocked, not a plain failure"
            )
        if g.secret_value_present:
            f.append(f"{p} secret values must never appear in reports, name only")
        if g.missing_secret and not g.provisioning_owner.strip():
            f.append(f"{p} provisioning owner required for {g.missing_secret}")
        if g.evidence_certified and g.missing_secret:
            f.append(
                f"{p} cutover evidence cannot be certified while {g.missing_secret} is missing"
            )
        if g.evidence_certified and not g.fresh_unblocked_success:
            f.append(f"{p} certification requires a fresh unblocked success")
        if g.blocked_age_hours > 72 and not g.escalated:
            f.append(f"{p} blocked >72h on a secret requires escalation")
        if not g.workflow.strip():
            f.append("workflow name required")
    return f


def _sound():
    return SecretGate(
        "cutover",
        "TURSO_FLEET_QUEUE_RW_TOKEN",
        False,
        "drewry",
        True,
        False,
        False,
        10.0,
        False,
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([SecretGate("w", "S")])
    print("queue_cutover_secret_gate_guard self-check OK")


if __name__ == "__main__":
    _self_check()
