#!/usr/bin/env python3
"""Guard slice for #22028 (lane PS)."""

GOOD = {
    "combining_width": 0,
    "zwj_emoji_cells": 2,
    "wide_char_cells": 2,
    "bidi_isolated": True,
    "trojan_source_rejected": True,
    "contrast_ratio": 7.0,
    "grapheme_clusters": True,
    "tab_width": 4,
}


def validate(r):
    e = []
    if not (lambda v: v == 0)(r.get("combining_width")):
        e.append("combining_zero")
    if not (lambda v: v == 2)(r.get("zwj_emoji_cells")):
        e.append("zwj_sequence_single")
    if not (lambda v: v == 2)(r.get("wide_char_cells")):
        e.append("wide_two")
    if not (lambda v: v is True)(r.get("bidi_isolated")):
        e.append("bidi_isolated")
    if not (lambda v: v is True)(r.get("trojan_source_rejected")):
        e.append("trojan_rejected")
    if not (lambda v: isinstance(v, (int, float)) and v >= 4.5)(
        r.get("contrast_ratio")
    ):
        e.append("contrast_aa")
    if not (lambda v: v is True)(r.get("grapheme_clusters")):
        e.append("grapheme_counted")
    if not (lambda v: isinstance(v, int) and 1 <= v <= 8)(r.get("tab_width")):
        e.append("tab_expanded")
    return e


def main():
    assert validate(GOOD) == [], validate(GOOD)
    print("OK")


if __name__ == "__main__":
    main()
