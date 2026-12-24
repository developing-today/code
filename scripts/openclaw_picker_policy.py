#!/usr/bin/env python3
"""OpenClaw model-picker presentation policy (#9551).

Exactly six pools with plain names, no grouping, no Copilot/Claude CLI
entries unless settings re-enable them; per-pool support line is the
unique union of its models' efforts/capabilities.
"""

from __future__ import annotations

POOLS = [
    "Workhorse pool",
    "Summit pool",
    "Scout pool",
    "Specialist pool",
    "Speed pool",
    "Small pool",
]
HIDDEN_PROVIDERS = ["Copilot", "Claude CLI"]
EFFORTS = ["low", "medium", "high"]


def render_picker(settings: dict | None = None) -> list[str]:
    settings = settings or {}
    entries = list(POOLS)
    if settings.get("show_hidden_providers"):
        entries += HIDDEN_PROVIDERS
    return entries


def check_picker(entries: list[str], settings: dict | None = None) -> list[str]:
    findings: list[str] = []
    settings = settings or {}
    for e in entries:
        if "(OpenCode Route pool)" in e:
            findings.append(f"suffixed pool name: {e}")
        if e.endswith("group") or e == "OpenCode Route":
            findings.append(f"grouping header present: {e}")
    for pool in POOLS:
        if pool not in entries:
            findings.append(f"missing pool: {pool}")
    if not settings.get("show_hidden_providers"):
        for h in HIDDEN_PROVIDERS:
            if h in entries:
                findings.append(f"hidden provider visible: {h}")
    return findings


def support_line(models: list[dict]) -> str:
    efforts = [e for e in EFFORTS if any(e in (m.get("efforts") or []) for m in models)]
    caps: list[str] = []
    for m in models:
        for c in m.get("capabilities") or []:
            if c not in caps:
                caps.append(c)
    parts = []
    if efforts:
        parts.append("Support: " + ", ".join(efforts))
    if caps:
        parts.append(", ".join(caps))
    return " · ".join(parts)


def check_effort(pool: str, effort: str, supported: dict) -> list[str]:
    if pool not in POOLS:
        return [f"unknown pool: {pool}"]
    if effort not in (supported.get(pool) or []):
        return [f"effort {effort} not supported by {pool}"]
    return []


def _self_check() -> None:
    assert check_picker(render_picker()) == []
    assert (
        support_line(
            [
                {"efforts": ["low"], "capabilities": ["tools"]},
                {"efforts": ["high", "low"], "capabilities": ["tools", "vision"]},
            ]
        )
        == "Support: low, high · tools, vision"
    )
    print("openclaw_picker_policy self-check ok")


if __name__ == "__main__":
    _self_check()
