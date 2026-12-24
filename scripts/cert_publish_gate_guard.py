#!/usr/bin/env python3
"""Cert publish gate guard (#13723, spec section 6.1).

`fleet cert publish plan|apply|status|verify`: plan, status
and verify are read-only; apply publishes root/issuer bundles
to the declared distribution points exactly as planned, and
is never executed against real production endpoints without
clearing the #9155 production gate.  Pure decision core;
live publication stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

VERBS = ("plan", "apply", "status", "verify")
READ_ONLY_VERBS = ("plan", "status", "verify")
BUNDLE_KINDS = ("root", "issuer")


@dataclass(frozen=True)
class PublishAction:
    action_id: str
    verb: str
    bundle_kind: str = "root"
    mutates: bool = False
    distribution_point_declared: bool = True
    production_target: bool = False
    gate_cleared: bool = False
    matches_plan: bool = True
    staging_matches: bool = True


def validate(actions) -> list:
    findings = []
    for a in actions:
        if a.verb not in VERBS:
            findings.append(
                f"{a.action_id}: unknown publish verb "
                f"{a.verb!r}")
            continue
        if a.bundle_kind not in BUNDLE_KINDS:
            findings.append(
                f"{a.action_id}: only root/issuer bundles "
                f"are published, not {a.bundle_kind!r}")
        if not a.distribution_point_declared:
            findings.append(
                f"{a.action_id}: distribution point must "
                f"be a declared section 3.5 point")
        if a.verb in READ_ONLY_VERBS and a.mutates:
            findings.append(
                f"{a.action_id}: publish {a.verb} is "
                f"read-only and must not mutate")
        if a.verb == "apply":
            if a.production_target and not a.gate_cleared:
                findings.append(
                    f"{a.action_id}: apply against real "
                    f"production endpoints needs the "
                    f"#9155 gate cleared first")
            if not a.matches_plan:
                findings.append(
                    f"{a.action_id}: apply publishes "
                    f"exactly as planned, no drift")
            if not a.staging_matches:
                findings.append(
                    f"{a.action_id}: staging behaviour "
                    f"must match the reviewed slice")
    return findings


def _self_check() -> None:
    assert validate([PublishAction("a1", "plan")]) == []
    assert validate([PublishAction(
        "a2", "apply", production_target=True)])
    print("cert_publish_gate_guard self-check OK")


if __name__ == "__main__":
    _self_check()
