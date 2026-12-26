#!/usr/bin/env python3
"""Resize guard for the id-tui-shell three-pane layout (#26048).

Focus cycling (KA/HC) covers Tab order; this slice covers resize:
every visible pane keeps its minimum width, panes collapse in
tree-before-list-before-detail order as width shrinks, the focused
pane is always visible, and allocated widths never exceed the
terminal width.
Pure stdlib; caller supplies layout rows.
"""

from __future__ import annotations

_PANES = ("tree", "list", "detail")
_MIN = {"tree": 16, "list": 20, "detail": 24}
_COLLAPSE_ORDER = ("tree", "list")  # detail collapses last


def check_layouts(rows):
    """rows: [{terminal_width,focused,widths:{pane:int}}] (0=collapsed)."""
    findings = []
    for row in rows:
        tw = row.get("terminal_width")
        widths = row.get("widths") or {}
        focused = row.get("focused")
        tag = f"w{tw}"
        if not isinstance(tw, int) or tw <= 0:
            findings.append(f"terminal-width-invalid:{tag}")
            continue
        total = 0
        for pane in _PANES:
            w = widths.get(pane, 0)
            if not isinstance(w, int) or w < 0:
                findings.append(f"width-invalid:{tag}:{pane}")
                continue
            total += w
            if 0 < w < _MIN[pane]:
                findings.append(f"pane-below-minimum:{tag}:{pane}:{w}")
        if total > tw:
            findings.append(f"widths-exceed-terminal:{tag}:{total}>{tw}")
        if focused not in _PANES:
            findings.append(f"focused-unknown:{tag}:{focused}")
        elif not widths.get(focused):
            findings.append(f"focused-pane-collapsed:{tag}:{focused}")
        # collapse order: a later pane collapsed while an earlier
        # non-focused pane is still visible breaks the order.
        for i, pane in enumerate(_COLLAPSE_ORDER):
            later = _PANES[i + 1 :]
            if (
                any(not widths.get(p) and p != focused for p in later)
                and widths.get(pane)
                and pane != focused
            ):
                findings.append(f"collapse-order:{tag}:{pane}-visible")
    return sorted(findings)


def _self_check():
    good = [
        {
            "terminal_width": 120,
            "focused": "detail",
            "widths": {"tree": 30, "list": 40, "detail": 50},
        }
    ]
    assert check_layouts(good) == []
    narrow = [
        {
            "terminal_width": 30,
            "focused": "detail",
            "widths": {"tree": 0, "list": 0, "detail": 30},
        }
    ]
    assert check_layouts(narrow) == []
    assert any(
        f.startswith("focused-pane-collapsed")
        for f in check_layouts([dict(narrow[0], focused="tree")])
    )
    print("three_pane_resize_guard self-check ok")


if __name__ == "__main__":
    _self_check()
