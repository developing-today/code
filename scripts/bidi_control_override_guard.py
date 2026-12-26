#!/usr/bin/env python3
"""BiDi control/override (Trojan-Source) rendering hygiene guard (#22028, lane NW slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for live wiring.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    text = record.get("text")
    if not isinstance(text, str):
        return ["text-missing"]
    overrides = {
        "\u202a",
        "\u202b",
        "\u202c",
        "\u202d",
        "\u202e",
        "\u2066",
        "\u2067",
        "\u2068",
        "\u2069",
    }
    found = [c for c in text if c in overrides]
    if found and not record.get("controls_escaped"):
        f.append("bidi-control-unescaped")
    if (
        found
        and record.get("context") == "code"
        and not record.get("controls_rejected")
    ):
        f.append("bidi-control-in-code-not-rejected")
    if record.get("user_text") and not record.get("isolated"):
        f.append("user-text-not-isolated")
    if record.get("dir") not in (None, "ltr", "rtl", "auto"):
        f.append("dir-invalid")
    if record.get("lang") is None and record.get("document"):
        f.append("lang-missing")
    if (
        record.get("contrast_ratio") is not None
        and record.get("contrast_ratio", 0) < 4.5
        and not record.get("large_text")
    ):
        f.append("contrast-below-aa")
    return f


GOOD = {
    "text": "hello",
    "user_text": True,
    "isolated": True,
    "dir": "auto",
    "lang": "en",
    "document": True,
    "contrast_ratio": 7.0,
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("bidi_control_override_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
