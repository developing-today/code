#!/usr/bin/env python3
"""Measured ECS workload-class preflight core (#21853).

Pure core: functional compatibility and meeting a declared update
budget are distinct verdicts; absence of measurement evidence is
``unknown``, never a pass; the limiting dimension is named; display
refresh alone never changes the canonical verdict. No frame
guarantee is assigned to an unmeasured workload.
"""

from __future__ import annotations

import math

DIMENSIONS = ("entity_iteration", "query", "component_access")
MAX_ENTITIES = 10_000_000


class PreflightError(ValueError):
    pass


def _positive_number(value, name):
    if (
        isinstance(value, bool)
        or not isinstance(value, (int, float))
        or not math.isfinite(value)
        or value <= 0
    ):
        raise PreflightError(f"{name} must be a positive finite number")
    return float(value)


def validate_budget(budget):
    if not isinstance(budget, dict):
        raise PreflightError("budget must be an object")
    entities = budget.get("entities")
    if (
        not isinstance(entities, int)
        or isinstance(entities, bool)
        or not 1 <= entities <= MAX_ENTITIES
    ):
        raise PreflightError("entities out of bound")
    out = {
        "entities": entities,
        "update_ms": _positive_number(budget.get("update_ms"), "update_ms"),
    }
    for dim in DIMENSIONS:
        if dim in budget:
            out[dim] = _positive_number(budget[dim], dim)
    return out


def validate_evidence(evidence):
    """Measurement evidence; every field that makes it reproducible
    is required, unobservable access stays labelled unknown."""
    if evidence is None:
        return None
    if not isinstance(evidence, dict):
        raise PreflightError("evidence must be an object or absent")
    for field in ("fixture", "guest_version", "host_profile", "hardware", "runtime"):
        if not isinstance(evidence.get(field), str) or not evidence[field].strip():
            raise PreflightError(f"evidence missing {field}")
    if evidence.get("signed") is not True:
        raise PreflightError("evidence must be signed")
    access = evidence.get("access", {})
    if not isinstance(access, dict):
        raise PreflightError("access must be an object")
    for name, kind in access.items():
        if kind not in ("read", "write", "unknown"):
            raise PreflightError(f"access kind for {name} unlabelled")
    measured = {}
    for dim in DIMENSIONS + ("update_ms",):
        if dim in evidence:
            measured[dim] = _positive_number(evidence[dim], dim)
    return {
        **evidence,
        "measured": measured,
        "unknown_access": sorted(n for n, k in access.items() if k == "unknown"),
    }


def preflight(
    required_capabilities, host_capabilities, budget, evidence=None, display_hz=None
):
    """Distinct functional / budget verdicts. ``display_hz`` is
    presentation cadence only and cannot move either verdict."""
    budget = validate_budget(budget)
    ev = validate_evidence(evidence)
    missing = sorted(set(required_capabilities) - set(host_capabilities))
    functional = "incompatible" if missing else "compatible"
    if ev is None or not ev["measured"]:
        return {
            "functional": functional,
            "missing": missing,
            "budget": "unknown",
            "limiting_dimension": None,
            "reason": "no measurement evidence; no frame "
            "guarantee for an unmeasured workload",
        }
    over = []
    for dim, limit in budget.items():
        if dim == "entities":
            continue
        got = ev["measured"].get(dim)
        if got is None:
            over.append((dim, None))
        elif got > limit:
            over.append((dim, got / limit))
    if over:
        unmeasured = [d for d, r in over if r is None]
        if unmeasured:
            return {
                "functional": functional,
                "missing": missing,
                "budget": "unknown",
                "limiting_dimension": unmeasured[0],
                "reason": "declared dimension unmeasured",
            }
        worst = max(over, key=lambda kv: kv[1])
        return {
            "functional": functional,
            "missing": missing,
            "budget": "over_budget",
            "limiting_dimension": worst[0],
            "over_ratio": round(worst[1], 4),
        }
    return {
        "functional": functional,
        "missing": missing,
        "budget": "within_budget",
        "limiting_dimension": None,
        "unknown_access": ev["unknown_access"],
    }


def _self_check():
    budget = {"entities": 10000, "update_ms": 8.0, "entity_iteration": 4.0}
    ev = {
        "fixture": "entity-iteration-query",
        "guest_version": "1",
        "host_profile": "desktop",
        "hardware": "x",
        "runtime": "y",
        "signed": True,
        "update_ms": 6.0,
        "entity_iteration": 3.0,
        "access": {"pos": "write", "native": "unknown"},
    }
    assert preflight(["ecs"], ["ecs"], budget)["budget"] == "unknown"
    assert preflight(["ecs"], ["ecs"], budget, ev, 60) == preflight(
        ["ecs"], ["ecs"], budget, ev, 240
    )
    slow = {**ev, "entity_iteration": 9.0}
    verdict = preflight(["ecs"], ["ecs"], budget, slow)
    assert verdict["functional"] == "compatible"
    assert verdict["budget"] == "over_budget"
    assert verdict["limiting_dimension"] == "entity_iteration"
    print("ecs_workload_preflight self-check ok")


if __name__ == "__main__":
    _self_check()
