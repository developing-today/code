#!/usr/bin/env python3
"""Classify D1/Turso checkpoint JSON shape differences with aggregate output.

CLI contract: no options or positionals. Reject unexpected arguments before
secret lookup or network access. The command reads only checkpoints rows and
prints aggregate categories; it never emits checkpoint identities or values.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections import Counter
from collections.abc import Callable
from datetime import UTC, datetime
from decimal import Decimal, InvalidOperation
from pathlib import Path

_PARITY_PATH = Path(__file__).with_name("queue_state_parity.py")
_PARITY_SPEC = importlib.util.spec_from_file_location(
    "queue_state_parity", _PARITY_PATH
)
if _PARITY_SPEC is None or _PARITY_SPEC.loader is None:
    raise RuntimeError("queue_state_parity helper is unavailable")
parity = importlib.util.module_from_spec(_PARITY_SPEC)
_PARITY_SPEC.loader.exec_module(parity)

TABLE = "checkpoints"
MAX_ROWS = 100_000
CHECKPOINT_SQL = "SELECT worker_id, key, value FROM checkpoints ORDER BY worker_id, key"


class JsonShapeError(RuntimeError):
    """A safe, value-free report failure."""


def _object_without_duplicate_keys(
    pairs: list[tuple[str, object]],
) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON object key")
        result[key] = value
    return result


def _reject_json_constant(_value: str) -> None:
    raise ValueError("non-standard JSON number")


def _parse_json(value: str) -> object:
    return json.loads(
        value,
        parse_int=Decimal,
        parse_float=Decimal,
        parse_constant=_reject_json_constant,
        object_pairs_hook=_object_without_duplicate_keys,
    )


def _json_type(value: object) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, Decimal):
        return "number"
    if isinstance(value, str):
        return "string"
    if isinstance(value, list):
        return "array"
    if isinstance(value, dict):
        return "object"
    raise ValueError("unsupported JSON value")


def _same_json_value(left: object, right: object) -> bool:
    """Compare JSON types recursively; object order is ignored, array order is not."""
    if isinstance(left, dict) and isinstance(right, dict):
        return left.keys() == right.keys() and all(
            _same_json_value(left[key], right[key]) for key in left
        )
    if isinstance(left, list) and isinstance(right, list):
        return len(left) == len(right) and all(
            _same_json_value(a, b) for a, b in zip(left, right)
        )
    if isinstance(left, Decimal) and isinstance(right, Decimal):
        return left == right
    return type(left) is type(right) and left == right


def _shape(value: object) -> tuple[object, ...]:
    """Return a recursive structure signature without serializing values."""
    if isinstance(value, dict):
        return (
            "object",
            tuple(sorted((key, _shape(child)) for key, child in value.items())),
        )
    if isinstance(value, list):
        return ("array", tuple(_shape(child) for child in value))
    return (_json_type(value),)


def _validated_rows(
    rows: list[dict[str, object]], source: str
) -> dict[tuple[str, str], str]:
    values: dict[tuple[str, str], str] = {}
    for row in rows:
        if (
            not isinstance(row, dict)
            or set(row) != {"worker_id", "key", "value"}
            or not all(
                isinstance(row[field], str) for field in ("worker_id", "key", "value")
            )
        ):
            raise JsonShapeError(f"{source} checkpoint query returned a malformed row")
        identity = (row["worker_id"], row["key"])
        if identity in values:
            raise JsonShapeError(
                f"{source} checkpoint query returned a duplicate identity"
            )
        values[identity] = row["value"]
    if len(values) > MAX_ROWS:
        raise JsonShapeError(f"{source} checkpoint scan exceeded the row bound")
    return values


def summarize_checkpoint_values(
    d1_rows: list[dict[str, object]], turso_rows: list[dict[str, object]]
) -> dict[str, object]:
    """Summarize raw and semantic differences; the oracle is exact identity-map comparison."""
    d1 = _validated_rows(d1_rows, "D1")
    turso = _validated_rows(turso_rows, "Turso")
    common = d1.keys() & turso.keys()
    raw_equal = sum(d1[key] == turso[key] for key in common)
    raw_mismatches = [key for key in common if d1[key] != turso[key]]

    semantic_equal = semantic_different = unparseable = 0
    shape_equal = shape_changed = 0
    root_type_pairs: Counter[str] = Counter()
    object_key_set_relation: Counter[str] = Counter(
        {"same": 0, "d1_only": 0, "turso_only": 0, "both_differ": 0}
    )
    array_length_relation: Counter[str] = Counter(
        {"same": 0, "d1_longer": 0, "turso_longer": 0}
    )

    for identity in raw_mismatches:
        try:
            d1_value = _parse_json(d1[identity])
            turso_value = _parse_json(turso[identity])
        except (InvalidOperation, RecursionError, ValueError, json.JSONDecodeError):
            unparseable += 1
            continue

        if _same_json_value(d1_value, turso_value):
            semantic_equal += 1
            continue

        semantic_different += 1
        d1_type, turso_type = _json_type(d1_value), _json_type(turso_value)
        root_type_pairs[f"{d1_type}->{turso_type}"] += 1
        if _shape(d1_value) == _shape(turso_value):
            shape_equal += 1
        else:
            shape_changed += 1

        if isinstance(d1_value, dict) and isinstance(turso_value, dict):
            d1_keys, turso_keys = set(d1_value), set(turso_value)
            if d1_keys == turso_keys:
                object_key_set_relation["same"] += 1
            elif d1_keys > turso_keys:
                object_key_set_relation["d1_only"] += 1
            elif turso_keys > d1_keys:
                object_key_set_relation["turso_only"] += 1
            else:
                object_key_set_relation["both_differ"] += 1
        if isinstance(d1_value, list) and isinstance(turso_value, list):
            if len(d1_value) == len(turso_value):
                array_length_relation["same"] += 1
            elif len(d1_value) > len(turso_value):
                array_length_relation["d1_longer"] += 1
            else:
                array_length_relation["turso_longer"] += 1

    return {
        "d1_rows": len(d1),
        "turso_rows": len(turso),
        "common_count": len(common),
        "raw_value_equal_count": raw_equal,
        "raw_value_mismatch_count": len(raw_mismatches),
        "semantic_equal_count": semantic_equal,
        "semantic_different_count": semantic_different,
        "json_unparseable_count": unparseable,
        "shape_equal_count": shape_equal,
        "shape_changed_count": shape_changed,
        "root_type_pairs": dict(sorted(root_type_pairs.items())),
        "object_key_set_relation": dict(sorted(object_key_set_relation.items())),
        "array_length_relation": dict(sorted(array_length_relation.items())),
    }


def _d1_checkpoint_rows(token: str, post: Callable) -> list[dict[str, object]]:
    rows = parity._read_d1(CHECKPOINT_SQL, token, post)
    _validated_rows(rows, "D1")
    return rows


def _turso_checkpoint_rows(token: str, post: Callable) -> list[dict[str, object]]:
    values = parity._read_turso(CHECKPOINT_SQL, token, post)
    rows: list[dict[str, object]] = []
    for row in values:
        if len(row) != 3:
            raise JsonShapeError("Turso checkpoint query returned a malformed row")
        rows.append({"worker_id": row[0], "key": row[1], "value": row[2]})
    _validated_rows(rows, "Turso")
    return rows


def build_report(
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Compare bounded D1 and retained Turso checkpoint value snapshots."""
    started_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
    d1_token = secret_get(parity.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.TURSO_TOKEN_SECRET)
    d1_rows = _d1_checkpoint_rows(d1_token, post)
    turso_rows = _turso_checkpoint_rows(turso_token, post)
    finished_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
    return {
        "checked_at": checked_at or finished_at,
        "snapshot_started_at": started_at,
        "snapshot_finished_at": finished_at,
        "read_only": True,
        "table": TABLE,
        "selected_columns": ["worker_id", "key", "value"],
        "d1_database_id": parity.D1_DATABASE_ID,
        "turso_database": parity.TURSO_DATABASE,
        "values_read": True,
        "values_emitted": False,
        "identity_emitted": False,
        "interpretation": "Aggregate classification of checkpoint JSON value shapes only; no values or identities are emitted and this does not authorize cutover.",
        **summarize_checkpoint_values(d1_rows, turso_rows),
    }


def main(
    argv: list[str] | None = None,
    *,
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    stdout=None,
    stderr=None,
) -> int:
    argv = sys.argv[1:] if argv is None else argv
    stdout = sys.stdout if stdout is None else stdout
    stderr = sys.stderr if stderr is None else stderr
    if argv:
        stderr.write("usage: queue_checkpoint_json_shapes.py (no arguments)\n")
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except (JsonShapeError, parity.ParityError) as exc:
        stderr.write(f"queue_checkpoint_json_shapes: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
