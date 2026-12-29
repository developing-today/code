#!/usr/bin/env python3
"""Guard core for #9437 (lane LF): real-adapter conformance / CI adoption plan.

Bounded slice only: validates a declared conformance plan. Production
adoption/migration/deployment remain separately authorized stages.
"""

FIXTURES = {"command", "receipt", "selector", "cursor", "authority"}


def audit(plan):
    f = []
    fixtures = set(plan.get("golden_fixtures") or [])
    for name in sorted(FIXTURES - fixtures):
        f.append(f"missing shared golden {name} fixture")
    if not plan.get("existing_adapters"):
        f.append("fixtures must run through existing adapters")
    if plan.get("new_service") or plan.get("new_backend"):
        f.append("no new service/backend in this slice")
    if not plan.get("ci_command"):
        f.append("owner-approved CI command must be named")
    if plan.get("ci_command") and not plan.get("ci_command_owner_approved"):
        f.append("CI command must be owner-approved before adoption")
    if not plan.get("migration_tests"):
        f.append("acceptance must include migration tests")
    if not plan.get("rollback_tests"):
        f.append("acceptance must include rollback tests")
    if plan.get("claims_live_acceptance") and not plan.get("live_evidence"):
        f.append("live/deployment acceptance must not be claimed without live evidence")
    if plan.get("implementation_claimed") and not plan.get("prerequisites_resolved"):
        f.append("implementation is a separate slice after prerequisites resolve")
    return f


def good():
    return {
        "golden_fixtures": sorted(FIXTURES),
        "existing_adapters": ["pm-stack", "fleet"],
        "ci_command": "make adapter-conformance",
        "ci_command_owner_approved": True,
        "migration_tests": True,
        "rollback_tests": True,
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("adapter_conformance_guard self-check OK")
