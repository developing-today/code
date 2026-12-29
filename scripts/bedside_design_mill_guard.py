#!/usr/bin/env python3
"""Bedside & Away design-mill guard (#9359).

The deployed app is a private prototype, not the completed spec:
current site and data are preserved without moving traffic or
changing access. Every substantive source statement maps to a
reviewed design, an explicit deferral, or an open question with
stable requirement IDs; built, deployed, and verified stay
distinct; identity/permissions, migration, event history,
credential rotation, and external-action approval are reviewed
before implementation; no external action or production change
is authorized by the spec alone.
"""


def evaluate(snap):
    f = []
    if snap.get("traffic_moved") or snap.get("access_changed"):
        f.append("prototype-traffic-or-access-changed")
    if not snap.get("stable_requirement_ids"):
        f.append("no-stable-requirement-ids")
    if not snap.get("every_statement_mapped"):
        f.append("unmapped-source-statements")
    if snap.get("built_deployed_verified_conflated"):
        f.append("built-deployed-verified-conflated")
    for area in (
        "identity_permissions",
        "data_migration",
        "event_history",
        "credential_rotation",
        "external_action_approval",
    ):
        if not snap.get("reviewed_" + area):
            f.append("unreviewed-before-implementation:" + area)
    if snap.get("implementation_before_review"):
        f.append("implementation-before-design-review")
    if snap.get("external_action_without_authorization"):
        f.append("external-action-without-authorization")
    if snap.get("spec_closed_before_breakdown_verified"):
        f.append("spec-closed-before-breakdown-verified")
    return f


def _self_check():
    ok = {
        "traffic_moved": False,
        "access_changed": False,
        "stable_requirement_ids": True,
        "every_statement_mapped": True,
        "built_deployed_verified_conflated": False,
        "reviewed_identity_permissions": True,
        "reviewed_data_migration": True,
        "reviewed_event_history": True,
        "reviewed_credential_rotation": True,
        "reviewed_external_action_approval": True,
        "implementation_before_review": False,
        "external_action_without_authorization": False,
        "spec_closed_before_breakdown_verified": False,
    }
    assert evaluate(ok) == []
    assert "unmapped-source-statements" in evaluate(
        dict(ok, every_statement_mapped=False)
    )
    print("bedside_design_mill_guard self-check OK")


if __name__ == "__main__":
    _self_check()
