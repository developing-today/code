#!/usr/bin/env python3
"""Guard for the gopls worktree live-proof evidence record (code#15098).

The three #961 checks only count when run through the currently running
mcpx daemon with the worktree-scoped config generation active. A direct
bridge call, or a proof from an unconnected CI runner, is not evidence.
"""

from __future__ import annotations

REQUIRED_SCOPE = "worktree"


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if not record.get("daemon_config_generation"):
        findings.append("daemon config generation not named")
    if record.get("mcpx_scope") != REQUIRED_SCOPE:
        findings.append(f"mcpx scope is not {REQUIRED_SCOPE!r}")
    if record.get("proof_route") == "direct-bridge":
        findings.append("direct bridge call is not through-mcpx proof")
    if record.get("proof_route") == "ci-runner":
        findings.append("unconnected CI runner proof refused")
    main = record.get("main_checkout") or {}
    if not main.get("go_package_api_ok"):
        findings.append("main checkout go_package_api did not return real API")
    if not main.get("session"):
        findings.append("main checkout check session not identified")
    linked = record.get("linked_worktree") or {}
    if not linked.get("go_package_api_ok"):
        findings.append("linked worktree go_package_api did not return real API")
    if not linked.get("root") or linked.get("root") != linked.get("expected_root"):
        findings.append("linked worktree proof not rooted in that worktree")
    if not linked.get("session"):
        findings.append("linked worktree check session not identified")
    instances = record.get("instances") or []
    checkouts = {i.get("checkout") for i in instances if i.get("checkout")}
    ids = {i.get("instance_id") for i in instances if i.get("instance_id")}
    if len(checkouts) < 2:
        findings.append("fewer than two distinct checkouts observed")
    if len(ids) < 2:
        findings.append("callers did not produce distinct gopls instances")
    if any(i.get("scope") != REQUIRED_SCOPE for i in instances):
        findings.append("an observed instance is not worktree-scoped")
    return findings


def _self_check() -> None:
    good = {
        "daemon_config_generation": "gen-42",
        "mcpx_scope": "worktree",
        "proof_route": "mcpx-daemon",
        "main_checkout": {"go_package_api_ok": True, "session": "s1"},
        "linked_worktree": {
            "go_package_api_ok": True,
            "root": "/wt/a",
            "expected_root": "/wt/a",
            "session": "s2",
        },
        "instances": [
            {"checkout": "/main", "instance_id": "g1", "scope": "worktree"},
            {"checkout": "/wt/a", "instance_id": "g2", "scope": "worktree"},
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("gopls_worktree_proof_guard self-check OK")


if __name__ == "__main__":
    _self_check()
