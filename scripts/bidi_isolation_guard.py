#!/usr/bin/env python3
"""BiDi isolation / Trojan-Source guard core (#22028).

id-render must remediate UAX #9 BiDi isolation and Trojan-Source
controls: user text embedded in a surrounding-direction context needs
isolate controls (FSI/PDI or bdi), explicit embedding/override
controls (LRE/RLE/LRO/RLO/PDF) in user content are refused, and an
unbalanced isolate is a finding, never silently closed at render.
This pure core pins those distinctions.
"""

ISOLATE_OPEN = {"\u2066", "\u2067", "\u2068"}  # LRI RLI FSI
ISOLATE_CLOSE = "\u2069"  # PDI
OVERRIDES = {"\u202a", "\u202b", "\u202d", "\u202e", "\u202c"}


def judge_user_text(text):
    if not isinstance(text, str):
        return "error", "user text is not a string"
    bad = sorted({hex(ord(c)) for c in text if c in OVERRIDES})
    if bad:
        return "trojan-source", (
            "explicit BiDi embedding/override controls %s in user "
            "content refused" % ",".join(bad)
        )
    depth = 0
    for c in text:
        if c in ISOLATE_OPEN:
            depth += 1
        elif c == ISOLATE_CLOSE:
            depth -= 1
            if depth < 0:
                return "unbalanced", "PDI without matching isolate open"
    if depth:
        return "unbalanced", "%d isolate(s) never closed" % depth
    return "ok", ""


def judge_embedding(user_direction, context_direction, isolated):
    if user_direction == context_direction:
        return "ok", ""
    if isolated:
        return "ok", ""
    return "unisolated", (
        "%s user text embedded in %s context without isolate "
        "controls reorders surrounding text" % (user_direction, context_direction)
    )


def _self_check():
    assert judge_user_text("plain")[0] == "ok"
    assert judge_user_text("a\u202eb")[0] == "trojan-source"
    assert judge_user_text("\u2068abc")[0] == "unbalanced"
    assert judge_user_text("\u2068abc\u2069")[0] == "ok"
    assert judge_embedding("rtl", "ltr", False)[0] == "unisolated"
    print("bidi_isolation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
