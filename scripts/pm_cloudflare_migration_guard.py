#!/usr/bin/env python3
"""Guard for #14107: PM stack migrates fully to Cloudflare hosting.

Bounded slice: cutover gates. One front door (Drew's D1 ruling), fallbacks
in order (CF Tunnel, then Tailscale DNS), no surface cut over before its
data plane and rollback are proven, and a laptop-off drill is required
before the laptop stops being a serving path.
"""

from __future__ import annotations

FALLBACK_ORDER = ["cloudflare-tunnel", "tailscale-dns"]


def validate_surface(surface: dict) -> list[str]:
    findings = []
    if surface.get("front_doors", 1) != 1:
        findings.append("not-one-front-door")
    if surface.get("fallbacks") != FALLBACK_ORDER:
        findings.append("fallback-order-wrong")
    if surface.get("cutover") and not surface.get("data_plane_proven"):
        findings.append("cutover-before-data-plane-proven")
    if surface.get("cutover") and not surface.get("rollback_proven"):
        findings.append("cutover-before-rollback-proven")
    if surface.get("laptop_serving_removed") and not surface.get(
        "laptop_off_drill_passed"
    ):
        findings.append("laptop-serving-removed-before-drill")
    if surface.get("direct_origin_exposed"):
        findings.append("direct-origin-exposed")
    return findings


def migration_state(surfaces: list[dict]) -> dict:
    findings = []
    for s in surfaces:
        findings += [f"{s.get('name', '?')}:{f}" for f in validate_surface(s)]
    cut = [s for s in surfaces if s.get("cutover")]
    return {
        "findings": findings,
        "cut_over": len(cut),
        "total": len(surfaces),
        "complete": bool(surfaces) and len(cut) == len(surfaces) and not findings,
    }


def _self_check() -> None:
    good = {
        "name": "pm-console",
        "front_doors": 1,
        "fallbacks": FALLBACK_ORDER,
        "cutover": True,
        "data_plane_proven": True,
        "rollback_proven": True,
        "laptop_serving_removed": True,
        "laptop_off_drill_passed": True,
    }
    assert validate_surface(good) == []
    assert migration_state([good])["complete"] is True
    bad = {**good, "laptop_off_drill_passed": False}
    assert "laptop-serving-removed-before-drill" in validate_surface(bad)
    print("pm_cloudflare_migration_guard self-check ok")


if __name__ == "__main__":
    _self_check()
