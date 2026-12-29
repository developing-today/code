#!/usr/bin/env python3
"""Wiring-readiness guard for the web-shell server switcher (#26243).

planServerSwitch (lane EP) and the fail-closed executeServerSwitch
(lane HC) landed; the umbrella stays open for main.ts wiring. This
core judges a wiring description before that hookup ships: every
planned step must have a hook, drafts must be preserved before any
reconnect, identity must refresh before the world socket reconnects,
asset reload comes last, and a partial failure must name a rollback
(or an explicit no-rollback reason) instead of leaving the shell
half-migrated. Pure stdlib; the caller supplies the wiring record.
"""

from __future__ import annotations

REQUIRED_STEPS = (
    "preserve-drafts",
    "refresh-identity",
    "reconnect-world-socket",
    "reload-changed-assets",
)


def check_wiring(wiring):
    """wiring: {"steps": [names in order], "hooks": {step: bool},
    "rollback": str|None, "target_validated": bool}.
    Returns sorted findings; empty means ready to wire."""
    findings = []
    steps = list(wiring.get("steps", []))
    hooks = wiring.get("hooks", {})
    if not wiring.get("target_validated"):
        findings.append("target-not-validated")
    for step in REQUIRED_STEPS:
        if step not in steps:
            findings.append(f"missing-step:{step}")
        elif not hooks.get(step):
            findings.append(f"missing-hook:{step}")
    for step in steps:
        if step not in REQUIRED_STEPS:
            findings.append(f"unknown-step:{step}")
    if len(steps) != len(set(steps)):
        findings.append("duplicate-step")
    present = [s for s in steps if s in REQUIRED_STEPS]
    if present != sorted(present, key=REQUIRED_STEPS.index):
        findings.append("steps-out-of-order")
    if (
        present
        and present[-1] != "reload-changed-assets"
        and "reload-changed-assets" in present
    ):
        findings.append("asset-reload-not-last")
    rollback = wiring.get("rollback")
    if not rollback or not str(rollback).strip():
        findings.append("no-rollback-declared")
    return sorted(findings)


def _self_check():
    good = {
        "steps": list(REQUIRED_STEPS),
        "hooks": {s: True for s in REQUIRED_STEPS},
        "rollback": "stay on origin server; drafts already preserved",
        "target_validated": True,
    }
    assert check_wiring(good) == []
    bad = dict(good, hooks={**good["hooks"], "preserve-drafts": False})
    assert check_wiring(bad) == ["missing-hook:preserve-drafts"]
    swapped = dict(
        good,
        steps=[
            "refresh-identity",
            "preserve-drafts",
            "reconnect-world-socket",
            "reload-changed-assets",
        ],
    )
    assert "steps-out-of-order" in check_wiring(swapped)
    print("server_switch_wiring_guard self-check ok")


if __name__ == "__main__":
    _self_check()
