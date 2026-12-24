#!/usr/bin/env python3
"""ProtoJSON conformance checks (#25820).

HTTP/JSON transcoding boundaries must use the canonical ProtoJSON
mapping, not ad-hoc JSON: 64-bit integers (int64/uint64 and the
fixed/sfixed variants) are quoted strings (a JSON number loses
precision past 2^53), ``google.protobuf.Value`` rejects NaN and
Infinity (not valid JSON numbers, and Value has no string form for
them), Timestamp/Duration use their RFC 3339 / decimal-seconds
string forms, ``Any`` carries an ``@type`` envelope, bytes are
base64, and enums serialize by name. This checker validates a
transcoded payload against a field-type schema and round-trips the
canonical forms.
"""

import base64
import math
import re
import sys
from datetime import datetime, timezone

INT64_TYPES = ("int64", "uint64", "fixed64", "sfixed64", "sint64")
INT32_TYPES = ("int32", "uint32", "fixed32", "sfixed32", "sint32")
_INT64_RE = re.compile(r"^-?(0|[1-9][0-9]*)$")
_TIMESTAMP_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?Z$")
_DURATION_RE = re.compile(r"^-?\d+(\.\d{1,9})?s$")
_RANGES = {
    "int64": (-(2**63), 2**63 - 1),
    "sint64": (-(2**63), 2**63 - 1),
    "sfixed64": (-(2**63), 2**63 - 1),
    "uint64": (0, 2**64 - 1),
    "fixed64": (0, 2**64 - 1),
    "int32": (-(2**31), 2**31 - 1),
    "sint32": (-(2**31), 2**31 - 1),
    "sfixed32": (-(2**31), 2**31 - 1),
    "uint32": (0, 2**32 - 1),
    "fixed32": (0, 2**32 - 1),
}


def encode_int64(value, type_name="int64"):
    """Canonical ProtoJSON form of a 64-bit integer: quoted string."""
    lo, hi = _RANGES[type_name]
    if not isinstance(value, int) or isinstance(value, bool):
        raise ValueError(f"{type_name} value must be an int: {value!r}")
    if not lo <= value <= hi:
        raise ValueError(f"{type_name} out of range: {value}")
    return str(value)


def decode_int64(text, type_name="int64"):
    if not isinstance(text, str) or not _INT64_RE.match(text):
        raise ValueError(
            f"{type_name} must be a quoted decimal string in ProtoJSON, got {text!r}"
        )
    value = int(text)
    lo, hi = _RANGES[type_name]
    if not lo <= value <= hi:
        raise ValueError(f"{type_name} out of range: {text}")
    return value


def validate_value(value, path="value"):
    """google.protobuf.Value: null/bool/finite number/string/list/
    struct only -- NaN and Infinity are rejected, never stringified."""
    errors = []
    if value is None or isinstance(value, (bool, str)):
        return errors
    if isinstance(value, (int, float)):
        if isinstance(value, float) and not math.isfinite(value):
            errors.append(
                f"{path}: google.protobuf.Value cannot carry "
                f"{value!r} (NaN/Infinity are not JSON numbers)"
            )
        return errors
    if isinstance(value, list):
        for i, item in enumerate(value):
            errors += validate_value(item, f"{path}[{i}]")
        return errors
    if isinstance(value, dict):
        for key, item in value.items():
            errors += validate_value(item, f"{path}.{key}")
        return errors
    return [f"{path}: unsupported Value type {type(value).__name__}"]


def validate_field(type_name, value, path="field"):
    """Validate one transcoded field against its proto type."""
    errors = []
    if type_name in INT64_TYPES:
        try:
            decode_int64(value, type_name)
        except ValueError as exc:
            errors.append(f"{path}: {exc}")
    elif type_name in INT32_TYPES:
        lo, hi = _RANGES[type_name]
        if (
            not isinstance(value, int)
            or isinstance(value, bool)
            or not lo <= value <= hi
        ):
            errors.append(
                f"{path}: {type_name} must be a JSON number "
                f"in [{lo}, {hi}], got {value!r}"
            )
    elif type_name in ("float", "double"):
        # ProtoJSON allows "NaN"/"Infinity"/"-Infinity" strings here --
        # unlike google.protobuf.Value.
        if isinstance(value, str):
            if value not in ("NaN", "Infinity", "-Infinity"):
                errors.append(f"{path}: invalid {type_name} string {value!r}")
        elif not isinstance(value, (int, float)) or isinstance(value, bool):
            errors.append(
                f"{path}: {type_name} must be number or "
                f"special-value string, got {value!r}"
            )
    elif type_name == "google.protobuf.Value":
        errors += validate_value(value, path)
    elif type_name == "google.protobuf.Timestamp":
        if not isinstance(value, str) or not _TIMESTAMP_RE.match(value):
            errors.append(
                f"{path}: Timestamp must be RFC 3339 UTC string, got {value!r}"
            )
        else:
            try:
                datetime.strptime(value[:19], "%Y-%m-%dT%H:%M:%S").replace(
                    tzinfo=timezone.utc
                )
            except ValueError:
                errors.append(f"{path}: invalid Timestamp {value!r}")
    elif type_name == "google.protobuf.Duration":
        if not isinstance(value, str) or not _DURATION_RE.match(value):
            errors.append(
                f"{path}: Duration must be decimal seconds "
                f"with 's' suffix, got {value!r}"
            )
    elif type_name == "google.protobuf.Any":
        if not isinstance(value, dict) or "@type" not in value:
            errors.append(f"{path}: Any needs an '@type' envelope")
        elif not str(value["@type"]).startswith("type.googleapis.com/"):
            errors.append(
                f"{path}: Any @type must be a type URL, got {value['@type']!r}"
            )
    elif type_name == "bytes":
        if not isinstance(value, str):
            errors.append(f"{path}: bytes must be base64 string")
        else:
            try:
                base64.b64decode(value, validate=True)
            except Exception:
                errors.append(f"{path}: bytes is not valid base64")
    elif type_name == "bool":
        if not isinstance(value, bool):
            errors.append(f"{path}: bool must be JSON true/false")
    elif type_name == "string":
        if not isinstance(value, str):
            errors.append(f"{path}: string field must be a JSON string")
    else:
        errors.append(f"{path}: unknown proto type {type_name!r}")
    return errors


def validate_message(schema, payload):
    """schema: {field: type_name}; payload: transcoded JSON object.
    Unknown fields are rejected (transcoding must not invent data)."""
    errors = []
    for field in payload:
        if field not in schema:
            errors.append(f"unknown field {field!r} not in schema")
    for field, type_name in schema.items():
        if field in payload and payload[field] is not None:
            errors += validate_field(type_name, payload[field], field)
    return errors


def _self_check():
    assert encode_int64(2**63 - 1) == "9223372036854775807"
    assert decode_int64("-9223372036854775808") == -(2**63)
    schema = {
        "id": "int64",
        "count": "uint64",
        "ratio": "double",
        "meta": "google.protobuf.Value",
        "at": "google.protobuf.Timestamp",
        "ttl": "google.protobuf.Duration",
        "blob": "bytes",
        "wrapped": "google.protobuf.Any",
    }
    good = {
        "id": "9007199254740993",
        "count": "18446744073709551615",
        "ratio": "NaN",
        "meta": {"tags": ["a"], "n": 1.5},
        "at": "2026-12-24T17:00:00Z",
        "ttl": "3.500s",
        "blob": "aGk=",
        "wrapped": {"@type": "type.googleapis.com/pkg.Msg"},
    }
    assert validate_message(schema, good) == []
    # Unquoted 64-bit int (precision loss past 2^53) is rejected.
    assert validate_message(schema, dict(good, id=9007199254740993))
    # NaN inside Value is rejected even though double allows "NaN".
    assert validate_message(schema, dict(good, meta={"x": float("nan")}))
    assert validate_message(schema, dict(good, meta=float("inf")))
    assert validate_message(schema, dict(good, wrapped={"value": 1}))
    print("protojson_conformance_check self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
