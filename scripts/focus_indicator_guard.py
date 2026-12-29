#!/usr/bin/env python3
"""Focus-indicator contract guard (#22028).

WCAG 2.2 focus slices landed today covered names, alt text, target
size, skip links, and BiDi isolation. This guard names the remaining
focus-visibility failures: outline removed with no replacement
(2.4.7), indicator contrast below 3:1 or thinner than 2px, a focused
element obscured by sticky chrome (2.4.11), positive tabindex
reordering focus (2.4.3), and focus lost to <body> after a re-render.
"""


def evaluate(snap):
    findings = []
    if snap.get("outline_removed") and not snap.get("replacement_indicator"):
        findings.append("outline-removed-no-replacement")
    contrast = snap.get("indicator_contrast")
    if contrast is None:
        findings.append("indicator-contrast-unknown")
    elif contrast < 3.0:
        findings.append("indicator-contrast-below-3-to-1")
    thickness = snap.get("indicator_thickness_px")
    if thickness is not None and thickness < 2:
        findings.append("indicator-thinner-than-2px")
    if snap.get("focused_obscured_by_sticky"):
        findings.append("focused-element-obscured")
    tabindex = snap.get("max_tabindex")
    if tabindex is not None and tabindex > 0:
        findings.append("positive-tabindex-reorders-focus")
    if snap.get("focus_lost_on_rerender"):
        findings.append("focus-lost-on-rerender")
    return findings


def _self_check():
    ok = {
        "outline_removed": False,
        "indicator_contrast": 4.5,
        "indicator_thickness_px": 2,
        "max_tabindex": 0,
    }
    assert evaluate(ok) == []
    assert "outline-removed-no-replacement" in evaluate(dict(ok, outline_removed=True))
    print("focus_indicator_guard self-check OK")


if __name__ == "__main__":
    _self_check()
