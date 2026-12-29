#!/usr/bin/env python3
"""Board theme publish guard (#13816).

Publish-time validation report core: theme_ref/foreign mode
schema present, legacy decode + round-trip proven, web and
terminal renderers wired (or honestly pending), foreign
themes never silently honored, report names every gap.
Pure decision core; live wiring stays with umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MODES = ("honor", "ignore", "sandbox")


@dataclass(frozen=True)
class ThemePublish:
    theme_id: str
    theme_ref: str = ""
    foreign_theme_mode: str = "honor"
    legacy_decode_tested: bool = False
    round_trip_tested: bool = False
    web_wired: bool = False
    terminal_wired: bool = False
    pending_surfaces_declared: bool = False
    validation_report: bool = False
    foreign_origin: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.theme_id in seen:
            f.append(f"{t.theme_id}: duplicate theme id")
        seen.add(t.theme_id)
        if not t.theme_ref.strip():
            f.append(f"{t.theme_id}: Post::theme_ref must be present")
        if t.foreign_theme_mode not in MODES:
            f.append(
                f"{t.theme_id}: unknown foreign_theme_mode {t.foreign_theme_mode!r}"
            )
        if t.foreign_origin and t.foreign_theme_mode == "honor":
            f.append(
                f"{t.theme_id}: foreign theme must not default to honor without explicit choice"
            )
        if not t.legacy_decode_tested:
            f.append(f"{t.theme_id}: legacy-decode test required")
        if not t.round_trip_tested:
            f.append(f"{t.theme_id}: round-trip test required")
        if not (t.web_wired and t.terminal_wired) and not t.pending_surfaces_declared:
            f.append(
                f"{t.theme_id}: unwired render surfaces must be declared pending, not implied done"
            )
        if not t.validation_report:
            f.append(f"{t.theme_id}: publish-time validation report required")
    return f


def _sound():
    return ThemePublish(
        "t1", "theme-1", "sandbox", True, True, True, True, False, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([ThemePublish("t2")])
    print("board_theme_publish_guard self-check OK")


if __name__ == "__main__":
    _self_check()
