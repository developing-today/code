#!/usr/bin/env python3
"""Guard (#13816): board theme contrast and non-colour cue discipline."""


def validate(r):
    f = []
    if not (
        isinstance(r.get("text_contrast"), (int, float)) and r["text_contrast"] >= 4.5
    ):
        f.append("text contrast ratio must be >= 4.5")
    if not (
        isinstance(r.get("large_text_contrast"), (int, float))
        and r["large_text_contrast"] >= 3.0
    ):
        f.append("large-text contrast ratio must be >= 3.0")
    if not (r.get("non_colour_cue") is True):
        f.append("meaning must not be colour-only")
    if not (r.get("foreign_theme_mode") in ("honor", "ignore", "prompt")):
        f.append("foreign theme mode must be explicit")
    if not (r.get("legacy_default") == "honor"):
        f.append("legacy decode must default to honor")
    if not (r.get("round_trip_lossless") is True):
        f.append("theme must round-trip losslessly")
    if not (r.get("terminal_fallback") is True):
        f.append("terminal fallback palette required")
    if not (r.get("unwired_declared_pending") is True):
        f.append("unwired surfaces must be declared pending")
    return f


GOOD = {
    "text_contrast": 7.0,
    "large_text_contrast": 4.5,
    "non_colour_cue": True,
    "foreign_theme_mode": "honor",
    "legacy_default": "honor",
    "round_trip_lossless": True,
    "terminal_fallback": True,
    "unwired_declared_pending": True,
}

if __name__ == "__main__":
    bad = validate(GOOD)
    assert not bad, bad
    print("board_theme_contrast_guard: self-check PASS")
