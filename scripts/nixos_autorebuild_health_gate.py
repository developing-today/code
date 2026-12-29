#!/usr/bin/env python3
"""Health gate for laptop NixOS auto-rebuild (#18338, U2).

Auto-rebuild may activate only when health gates pass: disk headroom,
no active user session disruption, previous generation retained for
rollback, and a failed gate defers (never forces) activation.
"""

from __future__ import annotations

MIN_FREE_GB = 20


def check_activation(state: dict) -> list[str]:
    findings: list[str] = []
    free = state.get("disk_free_gb")
    if free is None:
        findings.append("disk free space unmeasured")
    elif free < MIN_FREE_GB:
        findings.append(f"disk free {free}GB below {MIN_FREE_GB}GB floor")
    if state.get("active_user_session") and not state.get("session_safe"):
        findings.append("active user session: defer activation")
    if not state.get("previous_generation_retained"):
        findings.append("previous generation must be retained for rollback")
    if not state.get("build_succeeded"):
        findings.append("build must succeed before activation")
    if state.get("gate_failed") and state.get("activated_anyway"):
        findings.append("failed health gate must defer, never force activation")
    if state.get("activated") and not state.get("post_activation_health_ok"):
        findings.append("post-activation health check required")
    if state.get("consecutive_deferrals", 0) >= 3 and not state.get("escalated"):
        findings.append("3+ consecutive deferrals must escalate, not silently retry")
    if state.get("config_dirty"):
        findings.append("dirty config must not auto-activate")
    return findings


def _self_check() -> None:
    good = {
        "disk_free_gb": 100,
        "previous_generation_retained": True,
        "build_succeeded": True,
    }
    assert check_activation(good) == [], check_activation(good)
    print("nixos_autorebuild_health_gate self-check ok")


if __name__ == "__main__":
    _self_check()
