#!/usr/bin/env python3
"""Core Wasm guest vs typed component façade tick plan (#22774).

Pure core for the comparison contract: a bounded tick range
(1..256) returns integer steering values in bulk (one host call,
not one per entity), malformed input is rejected, ownership and
allocation bounds and trap behaviour are explicit, optional WASI
imports stay outside the deterministic world, and the original
guest path is kept if the wrapper changes semantics, adds ambient
I/O, or no second independent host can consume it.
"""
from __future__ import annotations

MAX_TICKS = 256
MAX_ENTITIES = 100_000
STEERING_BOUND = 1_000_000
AMBIENT_IMPORTS = ("wasi:filesystem", "wasi:sockets", "wasi:clocks",
                   "wasi:random", "wasi:io")


class FacadeError(ValueError):
    pass


def validate_plan(plan):
    ticks = plan.get("ticks")
    if not isinstance(ticks, int) or isinstance(ticks, bool) \
            or not 1 <= ticks <= MAX_TICKS:
        raise FacadeError(f"ticks must be 1..{MAX_TICKS}")
    entities = plan.get("entities")
    if not isinstance(entities, int) or not 1 <= entities <= MAX_ENTITIES:
        raise FacadeError("entities out of bound")
    start = plan.get("start_tick", 0)
    if not isinstance(start, int) or start < 0:
        raise FacadeError("start_tick must be a non-negative integer")
    imports = plan.get("imports", [])
    ambient = [i for i in imports
               if any(i.startswith(a) for a in AMBIENT_IMPORTS)]
    if ambient:
        raise FacadeError(f"ambient imports outside deterministic "
                          f"world: {ambient}")
    if plan.get("ownership") not in ("host", "guest"):
        raise FacadeError("ownership must be declared host or guest")
    if plan.get("trap") not in ("trap", "error-value"):
        raise FacadeError("trap behaviour must be declared")
    return {"start_tick": start, "ticks": ticks, "entities": entities,
            "host_calls": 1,  # bulk, never one per entity
            "transfer_bytes": ticks * entities * 4}


def validate_result(plan, values):
    """Exactly one ordered integer record per requested tick/entity."""
    want = plan["ticks"] * plan["entities"]
    if len(values) != want:
        raise FacadeError(f"want {want} steering values, "
                          f"got {len(values)}")
    for v in values:
        if not isinstance(v, int) or isinstance(v, bool) \
                or abs(v) > STEERING_BOUND:
            raise FacadeError("steering values must be bounded integers")
    return list(values)


def compare(core_values, facade_values, plan):
    core = validate_result(plan, core_values)
    facade = validate_result(plan, facade_values)
    return {"canonical_equal": core == facade,
            "ticks": plan["ticks"],
            "host_calls": {"core": 1, "facade": 1},
            "transfer_bytes": plan["ticks"] * plan["entities"] * 4}


def decide(*, canonical_equal, ambient_io, second_host,
           malformed_rejected=True):
    """Keep the original guest path unless the façade is proven."""
    if not canonical_equal:
        return "keep-core: wrapper changes policy semantics"
    if ambient_io:
        return "keep-core: wrapper adds ambient I/O"
    if not malformed_rejected:
        return "keep-core: malformed input not rejected"
    if not second_host:
        return "keep-core: no second independent host shown"
    return "facade-ok"


def reopen_core(plan):
    """Existing core guest reopens without the component feature."""
    checked = validate_plan({**plan, "imports": []})
    return {"runtime": "core", "component_feature": False, **checked}


def _self_check():
    plan = validate_plan({"ticks": 64, "entities": 10,
                          "ownership": "host", "trap": "trap"})
    assert compare([1] * 640, [1] * 640, plan)["canonical_equal"]
    print("wasm_tick_facade self-check ok")


if __name__ == "__main__":
    _self_check()
