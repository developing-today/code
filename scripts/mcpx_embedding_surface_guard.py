#!/usr/bin/env python3
"""mcpx embedding-surface guard (developing-today/code#1877).

Encodes the ordering decision: public Go package first, then the C ABI,
then WASM — each step only with a real caller. internal/ packages are
never importable surface, and mcpx-as-its-own-upstream (self-composition
over sockets, dynamic endpoint add) needs a loop guard and an identity
before it is safe to recommend. Pure policy core.
"""

from __future__ import annotations

ORDER = ["go_api", "c_abi", "wasm"]


def audit_embedding(plan: dict) -> list[str]:
    findings: list[str] = []
    surfaces = plan.get("surfaces") or {}
    for idx, name in enumerate(ORDER):
        surface = surfaces.get(name) or {}
        if not surface.get("planned"):
            continue
        for earlier in ORDER[:idx]:
            if not (surfaces.get(earlier) or {}).get("shipped"):
                findings.append(
                    f"{name} planned before {earlier} shipped; ordering is go_api -> c_abi -> wasm"
                )
        if not surface.get("callers"):
            findings.append(
                f"{name} has no named caller; build only what a caller needs"
            )
    for pkg in plan.get("public_packages") or []:
        if "/internal/" in pkg or pkg.endswith("/internal"):
            findings.append(f"{pkg}: internal/ packages are not importable surface")
    if (surfaces.get("c_abi") or {}).get("planned"):
        cabi = surfaces["c_abi"]
        if cabi.get("build_mode") not in ("c-archive", "c-shared"):
            findings.append("c_abi must declare build_mode c-archive or c-shared")
        if not cabi.get("memory_ownership"):
            findings.append("c_abi must document who frees returned memory")
    self_up = plan.get("self_upstream") or {}
    if self_up.get("enabled"):
        if not self_up.get("loop_guard"):
            findings.append(
                "self-upstream needs a loop guard (depth/identity cycle refusal)"
            )
        if not self_up.get("identity"):
            findings.append(
                "self-upstream needs its own identity, distinct from the parent daemon"
            )
        if self_up.get("max_depth", 0) < 1:
            findings.append("self-upstream max_depth must be a positive bound")
    dynamic = plan.get("dynamic_add") or {}
    if dynamic.get("enabled") and not dynamic.get("authenticated"):
        findings.append("dynamic endpoint add must be authenticated")
    return findings


def _self_check() -> None:
    good = {
        "surfaces": {
            "go_api": {"planned": True, "shipped": True, "callers": ["fleet"]}
        },
        "public_packages": ["github.com/developing-today/code/pkgs/mcpx/mcpx"],
        "self_upstream": {
            "enabled": True,
            "loop_guard": True,
            "identity": "mcpx-self",
            "max_depth": 2,
        },
        "dynamic_add": {"enabled": True, "authenticated": True},
    }
    assert audit_embedding(good) == [], audit_embedding(good)
    print("mcpx_embedding_surface_guard self-check OK")


if __name__ == "__main__":
    _self_check()
