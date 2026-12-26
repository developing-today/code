#!/usr/bin/env python3
"""Kitty keyboard trailing-field guard (#30909, lane OK slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for the live remainder.
"""

import sys

MAX_KEY_COMPONENTS = 3
MAX_MODIFIER_COMPONENTS = 2


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    key = record.get("key_components")
    if not isinstance(key, int) or isinstance(key, bool) or key < 1:
        f.append("key-components-missing")
    elif key > MAX_KEY_COMPONENTS:
        f.append("key-field-trailing-components-accepted")
    mod = record.get("modifier_components")
    if not isinstance(mod, int) or isinstance(mod, bool) or mod < 1:
        f.append("modifier-components-missing")
    elif mod > MAX_MODIFIER_COMPONENTS:
        f.append("modifier-field-trailing-components-accepted")
    if record.get("extra_semicolon_fields") != "reject":
        f.append("extra-semicolon-fields-not-rejected")
    if record.get("malformed_result") != "none":
        f.append("malformed-frame-not-fail-closed")
    if record.get("alternate_key_forms") not in ("shifted", "shifted-and-base"):
        f.append("valid-alternate-key-forms-undeclared")
    if record.get("regression_frames") is not True:
        f.append("trailing-field-regression-frames-missing")
    return f


GOOD = {
    "key_components": 3,
    "modifier_components": 2,
    "extra_semicolon_fields": "reject",
    "malformed_result": "none",
    "alternate_key_forms": "shifted-and-base",
    "regression_frames": True,
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("kitty_trailing_field_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
