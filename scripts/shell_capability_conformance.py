#!/usr/bin/env python3
"""Shell capability conformance policy core (#6279).

A shell is a capability statement: what it can honestly present,
what offline means for a journaled world, and which interactions
survive its input/display constraints.  A new shell is done when
it passes conformance, not when it demos.  This module is the
pure decision core: profiles are validated, conformance is judged
against a required capability set, presentation claims are checked
against declared capabilities, and reconnect catch-up is planned
from journal cursors.  Host wiring (actual shells) stays with the
umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, field

SHELL_KINDS = frozenset({"mobile-web", "pwa", "native", "tui", "hardware", "web"})
# Capabilities every shell must declare honestly, present or absent.
CORE_CAPABILITIES = frozenset(
    {
        "world-read",
        "world-write",
        "offline-read",
        "push-notify",
        "camera",
        "files",
        "sensors",
        "touch",
        "keyboard",
        "rotary",
    }
)
# Kinds that must work from a local read model when disconnected.
OFFLINE_KINDS = frozenset({"mobile-web", "pwa", "native", "hardware"})


@dataclass(frozen=True)
class ShellProfile:
    name: str
    kind: str
    capabilities: frozenset
    providers: tuple = ()  # capability-provider names (F13.7)
    demo_only: bool = False


@dataclass
class Report:
    ok: bool
    findings: list = field(default_factory=list)


def validate_profile(p: ShellProfile) -> Report:
    findings = []
    if not p.name or p.name.strip() != p.name:
        findings.append("shell name must be non-empty and unpadded")
    if p.kind not in SHELL_KINDS:
        findings.append(f"unknown shell kind: {p.kind!r}")
    unknown = set(p.capabilities) - CORE_CAPABILITIES
    if unknown:
        findings.append(f"undeclared capabilities: {sorted(unknown)}")
    if "world-read" not in p.capabilities:
        findings.append("every shell must present worlds (world-read)")
    if p.kind in OFFLINE_KINDS and "offline-read" not in p.capabilities:
        findings.append(f"{p.kind} shell needs an offline read model")
    if p.kind == "hardware" and not (
        {"touch", "rotary", "keyboard"} & set(p.capabilities)
    ):
        findings.append("hardware shell must declare an input mode")
    # Shell-specific powers arrive only through named providers.
    for cap in ("camera", "sensors"):
        if cap in p.capabilities and not p.providers:
            findings.append(f"{cap} requires a named capability provider")
    return Report(ok=not findings, findings=findings)


def conformance(p: ShellProfile, required) -> Report:
    """Pass only on the full required set; a demo never passes."""
    findings = list(validate_profile(p).findings)
    missing = set(required) - set(p.capabilities)
    if missing:
        findings.append(f"missing required capabilities: {sorted(missing)}")
    if p.demo_only:
        findings.append("demo-only shell cannot pass conformance")
    return Report(ok=not findings, findings=findings)


def honest_presentation(p: ShellProfile, claimed) -> Report:
    """What a shell advertises must be a subset of what it has."""
    overclaimed = set(claimed) - set(p.capabilities)
    findings = [f"overclaimed capability: {c}" for c in sorted(overclaimed)]
    return Report(ok=not findings, findings=findings)


def reconnect_plan(local_cursor: int, journal_head: int, retained_from: int) -> str:
    """Catch-up semantics for a journaled world after reconnect.

    Returns 'current', 'catch-up' (replay the gap), or 'resync'
    (gap older than retention; a fresh snapshot is required).
    """
    if local_cursor < 0 or journal_head < 0 or retained_from < 0:
        raise ValueError("cursors must be non-negative")
    if local_cursor > journal_head:
        return "resync"  # local state is ahead of the journal: forked
    if local_cursor == journal_head:
        return "current"
    if local_cursor < retained_from:
        return "resync"
    return "catch-up"


def _self_check() -> None:
    phone = ShellProfile(
        "phone",
        "pwa",
        frozenset(
            {
                "world-read",
                "world-write",
                "offline-read",
                "push-notify",
                "touch",
                "camera",
            }
        ),
        providers=("camera-provider",),
    )
    assert conformance(phone, {"world-read", "offline-read"}).ok
    assert not conformance(phone, {"sensors"}).ok
    assert reconnect_plan(5, 9, 0) == "catch-up"
    print("shell_capability_conformance self-check ok")


if __name__ == "__main__":
    _self_check()
