#!/usr/bin/env python3
"""CF-4 (#14944): PM front door + tunnel tier — route-state guard core.

Bounded slice: per-surface route state (hosted | tunnel) at the one
front door. Reads may fall back only with the fall visible; writes
never auto-fall. /health renders per-surface tier, deployed commit,
and age; a hosted<->tunnel flip that /health does not show is a
finding, as is a tunnel or Access posture that exists only live and
is not declared in repo config.
"""
from __future__ import annotations

ROUTE_STATES = ("hosted", "tunnel")
MAX_HEALTH_AGE_SECONDS = 3600


def check_surface(surface: dict) -> list[str]:
    findings: list[str] = []
    name = surface.get("name") or "unnamed"
    if surface.get("route_state") not in ROUTE_STATES:
        findings.append(f"{name}:bad-route-state")
    if surface.get("write_auto_fallback"):
        findings.append(f"{name}:write-auto-fallback")
    if surface.get("read_fallback") and not surface.get("fallback_visible"):
        findings.append(f"{name}:invisible-read-fallback")
    health = surface.get("health") or {}
    for field in ("tier", "deployed_commit", "age_seconds"):
        if health.get(field) in (None, ""):
            findings.append(f"{name}:health-missing-{field}")
    age = health.get("age_seconds")
    if isinstance(age, (int, float)) and age > MAX_HEALTH_AGE_SECONDS:
        findings.append(f"{name}:health-age-stale")
    if health.get("tier") and surface.get("route_state") \
            and health["tier"] != surface["route_state"]:
        findings.append(f"{name}:health-tier-mismatch")
    return findings


def check_front_door(surfaces: list[dict], *, tunnel_declared: bool,
                     access_posture_declared: bool,
                     direct_origin_exposed: bool) -> list[str]:
    findings: list[str] = []
    if not surfaces:
        findings.append("no-surfaces")
    names = [s.get("name") for s in surfaces]
    if len(set(names)) != len(names):
        findings.append("duplicate-surface")
    for surface in surfaces:
        findings.extend(check_surface(surface))
    if any(s.get("route_state") == "tunnel" for s in surfaces) \
            and not tunnel_declared:
        findings.append("tunnel-not-declared-in-repo")
    if not access_posture_declared:
        findings.append("access-posture-not-declared")
    if direct_origin_exposed:
        findings.append("direct-origin-exposed")
    return findings


def _good(name: str, state: str = "hosted") -> dict:
    return {"name": name, "route_state": state, "write_auto_fallback": False,
            "read_fallback": True, "fallback_visible": True,
            "health": {"tier": state, "deployed_commit": "abc1234",
                       "age_seconds": 120}}


def main() -> int:
    assert check_front_door([_good("alerts"), _good("queue", "tunnel")],
                            tunnel_declared=True,
                            access_posture_declared=True,
                            direct_origin_exposed=False) == []
    print("pm_front_door_route_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
