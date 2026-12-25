#!/usr/bin/env python3
"""PM identity composition guard (#19542, from #9079/#12832).

Production BROWSER_OAUTH composition rules: a deployed
pm-service Worker gets BROWSER_OAUTH from a repo composition
(not a test double); unauthenticated/unbound requests and
bindings with no live role_grant rows for the served tenant
receive no PM data; revocation lands within one request via
live re-resolution; an unresolvable tenant jurisdiction
(us/eu/fedramp) fails closed with the denial recorded;
role_grant scope is honoured cross-tenant.  Pure decision
core; the deployment stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

JURISDICTIONS = ("us", "eu", "fedramp")


@dataclass(frozen=True)
class Composition:
    comp_id: str
    browser_oauth_from_repo_composition: bool = True
    test_double_in_production: bool = False
    unauthenticated_gets_data: bool = False
    unbound_gets_data: bool = False
    no_live_roles_gets_data: bool = False
    revocation_within_one_request: bool = True
    jurisdiction: str = "us"
    unresolvable_jurisdiction_fails_closed: bool = True
    denial_recorded: bool = True
    role_scope_honoured_cross_tenant: bool = True


def validate(comps) -> list:
    findings = []
    for c in comps:
        if not c.browser_oauth_from_repo_composition:
            findings.append(
                f"{c.comp_id}: BROWSER_OAUTH is supplied by a composition in this repo"
            )
        if c.test_double_in_production:
            findings.append(f"{c.comp_id}: production composition is not a test double")
        if c.unauthenticated_gets_data or c.unbound_gets_data:
            findings.append(
                f"{c.comp_id}: unauthenticated or unbound request receives no PM data"
            )
        if c.no_live_roles_gets_data:
            findings.append(
                f"{c.comp_id}: no live role_grant rows for the served tenant means no PM data"
            )
        if not c.revocation_within_one_request:
            findings.append(
                f"{c.comp_id}: revocation lands within one request (live re-resolution)"
            )
        if c.jurisdiction not in JURISDICTIONS:
            findings.append(
                f"{c.comp_id}: jurisdiction {c.jurisdiction!r} must be one of {JURISDICTIONS}"
            )
        if not c.unresolvable_jurisdiction_fails_closed:
            findings.append(
                f"{c.comp_id}: unresolvable jurisdiction fails closed with no data"
            )
        if not c.denial_recorded:
            findings.append(f"{c.comp_id}: jurisdiction denial is recorded")
        if not c.role_scope_honoured_cross_tenant:
            findings.append(
                f"{c.comp_id}: role_grant scope is honoured for a tenant other than the Worker's own"
            )
    return findings


def _self_check() -> None:
    assert validate([Composition("c1")]) == []
    assert validate([Composition("c2", jurisdiction="moon")])
    print("pm_identity_composition_guard self-check ok")


if __name__ == "__main__":
    _self_check()
