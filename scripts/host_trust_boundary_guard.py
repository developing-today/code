#!/usr/bin/env python3
"""Host trust boundary guard (#10665, phase-14 v4 step 4).

Sealed-state boundary + operator/owner split rules: an agent
program is listed before it is hired, hired from a separate
host into a shared world, and drained/replaced mid-work with
audit-log continuity of who did what.  Sealed state never
crosses to the operator surface in plaintext; the owner
surface and operator surface are distinct; migration recovery
restores sealed state only to the replacement host.  Pure
decision core; the spike stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Hire:
    hire_id: str
    listed_in_registry: bool = True
    hired_from_separate_host: bool = True
    sealed_state_plaintext_on_operator_surface: bool = False
    operator_and_owner_surfaces_distinct: bool = True
    drained_before_replacement: bool = True
    audit_continuity_recorded: bool = True
    sealed_state_restored_only_to_replacement: bool = True
    chargeable_hosting_decided: bool = True


def validate(hires) -> list:
    findings = []
    for h in hires:
        if not h.listed_in_registry:
            findings.append(
                f"{h.hire_id}: agent program must be listed in the registry before hiring"
            )
        if not h.hired_from_separate_host:
            findings.append(
                f"{h.hire_id}: spike hires from a separate host into the shared world"
            )
        if h.sealed_state_plaintext_on_operator_surface:
            findings.append(
                f"{h.hire_id}: sealed state never appears in plaintext on the operator surface"
            )
        if not h.operator_and_owner_surfaces_distinct:
            findings.append(f"{h.hire_id}: operator and owner surfaces are distinct")
        if not h.drained_before_replacement:
            findings.append(
                f"{h.hire_id}: incumbent is drained before replacement mid-work"
            )
        if not h.audit_continuity_recorded:
            findings.append(
                f"{h.hire_id}: audit log shows continuity of who did what across the drain"
            )
        if not h.sealed_state_restored_only_to_replacement:
            findings.append(
                f"{h.hire_id}: migration recovery restores sealed state only to the replacement host"
            )
        if not h.chargeable_hosting_decided:
            findings.append(
                f"{h.hire_id}: hosting-as-chargeable-resource question must be decided, not assumed"
            )
    return findings


def _self_check() -> None:
    assert validate([Hire("h1")]) == []
    assert validate([Hire("h2", listed_in_registry=False)])
    print("host_trust_boundary_guard self-check ok")


if __name__ == "__main__":
    _self_check()
