#!/usr/bin/env python3
"""Guard for #1071 (native TUI client): input/keymap policy slice.

Distinct from lane JO's tui_shell_policy (layout/draw-blob): this checks
that every action is keyboard-reachable, bindings do not collide inside a
context, focus is visible, overlays escape, and resize redraws.
"""

import sys

RESERVED = {"ctrl-c": "quit", "ctrl-z": "suspend"}


def validate(record):
    findings = []
    actions = record.get("actions") or []
    if not actions:
        findings.append("no actions declared")
    seen = {}
    for action in actions:
        name = action.get("name") or "<unnamed>"
        keys = action.get("keys") or []
        context = action.get("context") or "global"
        if action.get("mouse_only"):
            findings.append(f"action {name} is mouse-only")
        if not keys:
            findings.append(f"action {name} has no key binding")
        for key in keys:
            slot = (context, key.lower())
            if slot in seen and seen[slot] != name:
                findings.append(
                    f"key {key} in context {context} bound to both "
                    f"{seen[slot]} and {name}"
                )
            seen[slot] = name
            reserved_for = RESERVED.get(key.lower())
            if reserved_for and name != reserved_for:
                findings.append(
                    f"reserved key {key} bound to {name}, not {reserved_for}"
                )
    if not record.get("focus_visible"):
        findings.append("keyboard focus is not visibly indicated")
    if record.get("has_overlays") and not record.get("overlay_escape"):
        findings.append("overlays cannot be dismissed with escape")
    if not record.get("resize_redraw"):
        findings.append("terminal resize does not trigger a redraw")
    if not record.get("keymap_help"):
        findings.append("no discoverable keymap help")
    return findings


def _self_check():
    good = {
        "actions": [
            {"name": "quit", "keys": ["q", "ctrl-c"], "context": "global"},
            {"name": "search", "keys": ["/"], "context": "selector"},
            {"name": "send", "keys": ["enter"], "context": "chat"},
        ],
        "focus_visible": True,
        "has_overlays": True,
        "overlay_escape": True,
        "resize_redraw": True,
        "keymap_help": True,
    }
    assert validate(good) == [], validate(good)
    bad = dict(good, focus_visible=False)
    assert validate(bad), "expected finding"
    print("tui_input_keymap_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
