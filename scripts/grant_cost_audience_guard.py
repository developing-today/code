#!/usr/bin/env python3
"""grant_cost_audience_guard (#23196). Grant-level cost/audience terms: admission cost and audience carried on the grant, authority/attenuation and rate-bucket transition semantics before nondefault terms, admission enforces terms, refusals journaled. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class GrantCostAudienceGuardSlice:
    name: str
    cost_carried: bool = False
    audience_carried: bool = False
    attenuation_defined: bool = False
    bucket_transition_defined: bool = False
    admission_enforces: bool = False
    refusals_journaled: bool = False
    default_rate_fixed: bool = False
    nondefault_needs_terms: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.cost_carried:
            f.append(f"{t.name}: grant must carry admission cost")
        if not t.audience_carried:
            f.append(f"{t.name}: grant must carry audience")
        if not t.attenuation_defined:
            f.append(
                f"{t.name}: authority/attenuation semantics required before nondefault terms"
            )
        if not t.bucket_transition_defined:
            f.append(f"{t.name}: rate-bucket transition semantics required")
        if not t.admission_enforces:
            f.append(f"{t.name}: admission must enforce grant terms")
        if not t.refusals_journaled:
            f.append(f"{t.name}: rate refusals must be journaled")
        if not t.default_rate_fixed:
            f.append(f"{t.name}: fixed default chat rate preserved when terms absent")
        if not t.nondefault_needs_terms:
            f.append(f"{t.name}: nondefault terms refused without cost/audience")
    return f


def _sound():
    return GrantCostAudienceGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([GrantCostAudienceGuardSlice("s2")])
    print("grant_cost_audience_guard self-check OK")


if __name__ == "__main__":
    _self_check()
