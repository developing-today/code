"""RFC 8785 JSON Canonicalization Scheme (JCS) harness (issue #26507).

Canonicalizes JSON values the JCS way: object keys sorted by their UTF-16
code-unit sequence (so astral-plane keys sort by surrogate, not code point),
numbers serialized per ECMAScript Number::toString (-0 becomes 0, 1e23
becomes 1e+23), minimal string escaping, no whitespace. The same vectors
must hold in JS, Python, and Rust. Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import json
import math


def _number(value: float) -> str:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise TypeError("not a JSON number")
    number = float(value)
    if math.isnan(number) or math.isinf(number):
        raise ValueError("NaN/Infinity are not JSON numbers")
    if number == 0:
        return "0"  # covers -0
    if number.is_integer() and abs(number) < 1e21:
        return str(int(number))
    text = repr(number)  # Python shortest round-trip, like ECMAScript
    if "e" in text:
        mantissa, exponent = text.split("e")
        exp = int(exponent)
        if mantissa.endswith(".0"):
            mantissa = mantissa[:-2]
        return f"{mantissa}e{'+' if exp >= 0 else '-'}{abs(exp)}"
    return text


def canonicalize(value) -> str:
    if value is None:
        return "null"
    if value is True:
        return "true"
    if value is False:
        return "false"
    if isinstance(value, (int, float)):
        return _number(value)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    if isinstance(value, (list, tuple)):
        return "[" + ",".join(canonicalize(item) for item in value) + "]"
    if isinstance(value, dict):
        keys = sorted(value, key=lambda k: k.encode("utf-16-be"))
        return (
            "{"
            + ",".join(
                canonicalize(key) + ":" + canonicalize(value[key]) for key in keys
            )
            + "}"
        )
    raise TypeError(f"not a JSON value: {type(value).__name__}")
