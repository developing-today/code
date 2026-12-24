#!/usr/bin/env python3
"""Focus-cycling invariants for the three-pane world mux (#26048).

ThreePaneFocus Tab/BackTab cycling, wide three-pane regions and
narrow collapse to the focused pane landed (lane HC); the umbrella
stays open for wiring focus cycling into shell key handling. This
core pins the contract that wiring must preserve: Tab visits every
visible pane exactly once before wrapping, BackTab is Tab's exact
inverse, narrow collapse always shows the focused pane, resize never
changes which pane is focused, and no region is narrower than the
declared minimum while three panes are shown. Pure stdlib.
"""

from __future__ import annotations

PANES = ("tree", "list", "detail")
MIN_PANE_COLS = 16
WIDE_MIN_COLS = 72


def cycle(focus, direction, visible=PANES):
    if focus not in visible:
        raise ValueError(f"focus-not-visible:{focus}")
    step = 1 if direction == "tab" else -1
    return visible[(visible.index(focus) + step) % len(visible)]


def visible_panes(cols, focus):
    if focus not in PANES:
        raise ValueError(f"unknown-pane:{focus}")
    if cols >= WIDE_MIN_COLS:
        return PANES
    return (focus,)


def check_layout(cols, focus, widths):
    """widths: {pane: cols} for the panes actually drawn."""
    findings = []
    shown = visible_panes(cols, focus)
    if focus not in shown:
        findings.append("focused-pane-hidden")
    if set(widths) != set(shown):
        findings.append(
            f"drawn-panes-mismatch:{sorted(widths)}!={sorted(shown)}")
    if len(shown) == 3:
        for pane in shown:
            if widths.get(pane, 0) < MIN_PANE_COLS:
                findings.append(f"pane-too-narrow:{pane}:{widths.get(pane)}")
    if sum(widths.values()) > cols:
        findings.append(f"widths-exceed-terminal:{sum(widths.values())}>{cols}")
    return sorted(findings)


def _self_check():
    seen, focus = [], "tree"
    for _ in PANES:
        seen.append(focus)
        focus = cycle(focus, "tab")
    assert seen == list(PANES) and focus == "tree"
    assert cycle(cycle("list", "tab"), "backtab") == "list"
    assert visible_panes(40, "detail") == ("detail",)
    assert check_layout(90, "list",
                        {"tree": 24, "list": 33, "detail": 33}) == []
    print("three_pane_focus_guard self-check ok")


if __name__ == "__main__":
    _self_check()
