#!/usr/bin/env python3
"""Conductor identity-enrollment guard (#16840).

fleet-conductor had no enrolled identity of its own, so every
cycle withheld dispatch. The conductor identity must be enrolled,
distinct from the operator, bound to its task, and doctor-verified
before dispatch; an unenrolled conductor names why it withholds.
Live wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class ConductorIdentity:
    conductor: str
    identity: str = "fleet-conductor"
    operator_identity: str = "felix"
    enrolled: bool = True
    bound_task: str = "session-sweep-dispatch"
    doctor_verified: bool = True
    dispatched: bool = True
    withhold_reason: str = ""


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"{r.conductor}:"
        if r.conductor in seen:
            f.append(f"{p} duplicate conductor identity record")
        seen.add(r.conductor)
        if not r.identity:
            f.append(f"{p} conductor names no identity of its own")
        if r.identity and r.identity == r.operator_identity:
            f.append(f"{p} conductor identity is the operator identity, not its own")
        if r.dispatched and not r.enrolled:
            f.append(f"{p} dispatched without an enrolled identity")
        if r.dispatched and not r.doctor_verified:
            f.append(f"{p} dispatched before doctor verification of the identity")
        if r.enrolled and not r.bound_task:
            f.append(f"{p} enrolled identity bound to no task")
        if not r.dispatched and not r.withhold_reason:
            f.append(f"{p} dispatch withheld with no reason named")
        if not r.enrolled and not r.withhold_reason:
            f.append(f"{p} unenrolled conductor does not name the enrollment gap")
    return f


def _self_check():
    assert validate([ConductorIdentity("amd-6")]) == []
    assert validate([ConductorIdentity("amd-6", enrolled=False, dispatched=False)])
    print("conductor_identity_enrollment_guard self-check OK")


if __name__ == "__main__":
    _self_check()
