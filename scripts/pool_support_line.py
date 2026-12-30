#!/usr/bin/env python3
"""OpenClaw picker pool support-line core (#18689).

Under each pool, at most one line: the efforts that pool supports
plus the unique union of its models' capability sets. Effort is
settable for OpenCode route pools, validated against the pool's
own supported set. Nothing is fabricated: a pool with no measured
effort data renders no effort claim and is flagged, per the
#9399 D1 rule that effort values come from per-pool data only.
Gate rechecked 2026-12-24: #20066 (D1-S4) is closed and per-pool
effort data is present on main, discharging the Dec-15 park.
"""

from __future__ import annotations

EFFORT_ORDER = ("low", "medium", "high", "xhigh")
ROUTE_KINDS = ("opencode-route", "other")


class PoolError(ValueError):
    pass


def _pool_parts(pool):
    if not isinstance(pool, dict) or not pool.get("name"):
        raise PoolError("pool needs a name")
    models = pool.get("models")
    if not isinstance(models, list) or not models:
        raise PoolError(f"pool {pool['name']!r} needs models")
    efforts, caps = set(), set()
    for m in models:
        for e in m.get("efforts", []):
            if e not in EFFORT_ORDER:
                raise PoolError(f"unknown effort {e!r} in pool {pool['name']!r}")
            efforts.add(e)
        caps.update(m.get("capabilities", []))
    ordered = [e for e in EFFORT_ORDER if e in efforts]
    return ordered, sorted(caps)


def support_line(pool):
    """At most one line per pool, or None (flagged) when the pool
    has no measured effort data to claim."""
    efforts, caps = _pool_parts(pool)
    if not efforts:
        return {
            "pool": pool["name"],
            "line": None,
            "finding": "no-measured-effort-data; render no "
            "support claim rather than fabricate one",
        }
    line = "Support: " + ", ".join(efforts)
    if caps:
        line += " · " + ", ".join(caps)
    if "\n" in line:
        raise PoolError("support line must be a single line")
    return {
        "pool": pool["name"],
        "line": line,
        "efforts": efforts,
        "capabilities": caps,
    }


def render_picker(pools):
    names = [p.get("name") for p in pools]
    if len(names) != len(set(names)):
        raise PoolError("duplicate pool names in picker")
    return [support_line(p) for p in pools]


def set_effort(pool, effort):
    """Effort is settable for OpenCode route pools, only to a rung
    the pool actually supports."""
    kind = pool.get("kind", "opencode-route")
    if kind not in ROUTE_KINDS:
        raise PoolError(f"unknown pool kind {kind!r}")
    if kind != "opencode-route":
        raise PoolError(
            f"effort is settable for OpenCode route pools, not {kind!r} pools"
        )
    efforts, _ = _pool_parts(pool)
    if effort not in EFFORT_ORDER:
        raise PoolError(f"unknown effort {effort!r}")
    if effort not in efforts:
        raise PoolError(
            f"pool {pool['name']!r} does not support {effort!r}; "
            f"supported: {', '.join(efforts) or 'none measured'}"
        )
    return {"pool": pool["name"], "effort": effort, "settable": True}


def _self_check():
    pool = {
        "name": "workhorse",
        "kind": "opencode-route",
        "models": [
            {"efforts": ["medium", "low"], "capabilities": ["tools"]},
            {"efforts": ["high"], "capabilities": ["tools", "vision"]},
        ],
    }
    out = support_line(pool)
    assert out["line"] == "Support: low, medium, high · tools, vision"
    assert set_effort(pool, "high")["settable"]
    print("pool_support_line self-check ok")


if __name__ == "__main__":
    _self_check()
