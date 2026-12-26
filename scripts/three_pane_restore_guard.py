#!/usr/bin/env python3
"""Persisted-layout restore guard for the three-pane mux (#26048).

Focus cycling and resize were pinned by earlier lanes; this core
judges restoring a persisted layout: version must be current,
exactly the tree/list/detail panes exist, no world is assigned to
two panes, every world is known, focus lands on a visible pane,
and visible widths sum to the terminal width. Pure stdlib.
"""

from __future__ import annotations

PANES = ("tree", "list", "detail")


def check_restore(layout, known_worlds, terminal_width, current_version):
    findings = []
    version = layout.get("version")
    if version is None:
        findings.append("missing-layout-version")
    elif version < current_version:
        findings.append(f"stale-layout-version:{version}<{current_version}")
    elif version > current_version:
        findings.append(f"future-layout-version:{version}>{current_version}")
    panes = layout.get("panes", {})
    for pane in sorted(panes):
        if pane not in PANES:
            findings.append(f"unknown-pane:{pane}")
    for pane in PANES:
        if pane not in panes:
            findings.append(f"missing-pane:{pane}")
    worlds = {}
    visible_width = 0
    for pane in PANES:
        entry = panes.get(pane)
        if not entry:
            continue
        world = entry.get("world")
        if world is not None:
            if world not in known_worlds:
                findings.append(f"unknown-world:{pane}:{world}")
            if world in worlds:
                findings.append(f"duplicate-world:{world}:{worlds[world]}:{pane}")
            worlds.setdefault(world, pane)
        width = entry.get("width", 0)
        if width < 0:
            findings.append(f"negative-width:{pane}:{width}")
        if entry.get("collapsed"):
            if width:
                findings.append(f"collapsed-with-width:{pane}:{width}")
        else:
            visible_width += width
    if panes and visible_width != terminal_width:
        findings.append(f"width-sum-mismatch:{visible_width}!={terminal_width}")
    focus = layout.get("focus")
    if focus is not None:
        if focus not in PANES:
            findings.append(f"focus-unknown-pane:{focus}")
        elif panes.get(focus, {}).get("collapsed"):
            findings.append(f"focus-collapsed-pane:{focus}")
        elif focus not in panes:
            findings.append(f"focus-missing-pane:{focus}")
    return sorted(set(findings))


def _self_check():
    layout = {
        "version": 2,
        "focus": "list",
        "panes": {
            "tree": {"world": "w1", "width": 20},
            "list": {"world": "w2", "width": 30},
            "detail": {"world": "w3", "width": 50},
        },
    }
    assert check_restore(layout, {"w1", "w2", "w3"}, 100, 2) == []
    bad = dict(layout, version=1)
    assert check_restore(bad, {"w1", "w2", "w3"}, 100, 2) == [
        "stale-layout-version:1<2"
    ]
    print("three_pane_restore_guard self-check ok")


if __name__ == "__main__":
    _self_check()
