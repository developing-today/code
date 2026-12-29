#!/usr/bin/env python3
"""checklist_locale_overlay_guard (#21857). Portable checklist localization: stable message IDs, versioned community overlay explicitly selected, same checklist on web and terminal, two locales in first slice, fallback declared. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class ChecklistLocaleOverlayGuardSlice:
    name: str
    stable_message_ids: bool = False
    overlay_versioned: bool = False
    overlay_explicit: bool = False
    web_surface: bool = False
    terminal_surface: bool = False
    two_locales: bool = False
    fallback_declared: bool = False
    publisher_provenance: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.stable_message_ids:
            f.append(f"{t.name}: stable message IDs required")
        if not t.overlay_versioned:
            f.append(f"{t.name}: community overlay must be versioned")
        if not t.overlay_explicit:
            f.append(f"{t.name}: community overlay only when explicitly selected")
        if not t.web_surface:
            f.append(f"{t.name}: web surface must render selected locale")
        if not t.terminal_surface:
            f.append(f"{t.name}: terminal surface must render selected locale")
        if not t.two_locales:
            f.append(f"{t.name}: first slice needs two locales")
        if not t.fallback_declared:
            f.append(f"{t.name}: missing-string fallback must be declared")
        if not t.publisher_provenance:
            f.append(f"{t.name}: overlay publisher provenance required")
    return f


def _sound():
    return ChecklistLocaleOverlayGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([ChecklistLocaleOverlayGuardSlice("s2")])
    print("checklist_locale_overlay_guard self-check OK")


if __name__ == "__main__":
    _self_check()
