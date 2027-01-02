#!/usr/bin/env python3
"""Classify D1/Turso checkpoint mismatches with aggregate-only output.

CLI contract: run with no arguments. Reject other invocations before secret
lookup or network access. SELECT-only reads keep row data in memory; output
contains counts and source metadata, never row identities or values.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Iterable
from datetime import UTC, datetime
from decimal import Decimal, InvalidOperation
from urllib.error import HTTPError, URLError
from urllib.parse import urlparse
from urllib.request import Request, urlopen

D1_ACCOUNT_ID = "234b866b99ce2b142d7963d8d139cbfa"
D1_DATABASE_ID = "c17186b0-e27f-4b0b-9429-54c1ecf2f4fb"
D1_QUERY_URL = (
    "https://api.cloudflare.com/client/v4/accounts/"
    f"{D1_ACCOUNT_ID}/d1/database/{D1_DATABASE_ID}/query"
)
TURSO_DATABASE = "fleet-queue"
TURSO_ORG = "dezren39"
TURSO_PIPELINE_URL = (
    f"https://{TURSO_DATABASE}-{TURSO_ORG}.aws-us-east-1.turso.io/v2/pipeline"
)
D1_TOKEN_SECRET = "cloudflare.api-token-day-to-day"
TURSO_TOKEN_SECRET = "turso.fleet-queue-rw-token"
CHECKPOINT_QUERY = (
    "SELECT worker_id, key, value, updated_at FROM checkpoints ORDER BY worker_id, key"
)
Row = tuple[str, str, str, str]


class ClassificationError(RuntimeError):
    """A safe, value-free query or decoding failure."""


def _json_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON object key")
        result[key] = value
    return result


def _reject_json_constant(value: str) -> None:
    raise ValueError("non-standard JSON number")


def _parse_json_value(value: str) -> object:
    return json.loads(
        value,
        parse_int=Decimal,
        parse_float=Decimal,
        parse_constant=_reject_json_constant,
        object_pairs_hook=_json_object,
    )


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


def classify_json_values(d1_value: str, turso_value: str) -> str:
    """Classify parsed JSON semantics, treating malformed/non-standard JSON as unknown."""
    try:
        return (
            "semantically_equal"
            if _same_json_value(
                _parse_json_value(d1_value), _parse_json_value(turso_value)
            )
            else "semantically_different"
        )
    except (InvalidOperation, RecursionError, ValueError, json.JSONDecodeError):
        return "unparseable"


def compare_timestamps(d1_value: str, turso_value: str) -> str:
    """Compare ISO-8601 timestamps as instants, not as their source strings."""
    try:
        d1 = datetime.fromisoformat(d1_value)
        turso = datetime.fromisoformat(turso_value)
        if d1.utcoffset() is None or turso.utcoffset() is None:
            return "unparseable"
        d1_utc, turso_utc = d1.astimezone(UTC), turso.astimezone(UTC)
    except (OverflowError, ValueError):
        return "unparseable"
    if d1_utc < turso_utc:
        return "d1_earlier"
    if d1_utc > turso_utc:
        return "d1_later"
    return "equal"


def summarize_mismatches(
    d1_rows: Iterable[Row], turso_rows: Iterable[Row]
) -> dict[str, int]:
    """Aggregate mismatched shared rows; row-map equality is the oracle."""
    d1_list, turso_list = list(d1_rows), list(turso_rows)
    for rows in (d1_list, turso_list):
        if any(
            not isinstance(row, tuple)
            or len(row) != 4
            or any(not isinstance(cell, str) for cell in row)
            for row in rows
        ):
            raise ValueError("checkpoint row is malformed")
    d1 = {(row[0], row[1]): (row[2], row[3]) for row in d1_list}
    turso = {(row[0], row[1]): (row[2], row[3]) for row in turso_list}
    if len(d1) != len(d1_list) or len(turso) != len(turso_list):
        raise ValueError("duplicate checkpoint identity")

    common = d1.keys() & turso.keys()
    mismatches = [key for key in common if d1[key] != turso[key]]
    counts = {
        "common_count": len(common),
        "exact_row_equal_count": len(common) - len(mismatches),
        "row_mismatch_count": len(mismatches),
        "value_json_semantically_equal_count": 0,
        "value_json_semantically_different_count": 0,
        "value_json_unparseable_count": 0,
        "d1_timestamp_earlier_count": 0,
        "d1_timestamp_later_count": 0,
        "timestamp_equal_count": 0,
        "timestamp_unparseable_count": 0,
    }
    for key in mismatches:
        d1_value, d1_timestamp = d1[key]
        turso_value, turso_timestamp = turso[key]
        json_class = classify_json_values(d1_value, turso_value)
        counts[f"value_json_{json_class}_count"] += 1
        timestamp_class = compare_timestamps(d1_timestamp, turso_timestamp)
        timestamp_key = {
            "d1_earlier": "d1_timestamp_earlier_count",
            "d1_later": "d1_timestamp_later_count",
            "equal": "timestamp_equal_count",
            "unparseable": "timestamp_unparseable_count",
        }[timestamp_class]
        counts[timestamp_key] += 1
    return counts


def _post_json(url: str, token: str, payload: dict[str, object]) -> dict[str, object]:
    request = Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        },
        method="POST",
    )
    try:
        with urlopen(request, timeout=60) as response:
            body = json.loads(response.read())
    except HTTPError as error:
        raise ClassificationError(
            f"read-only query to {urlparse(url).hostname} returned HTTP {error.code}"
        ) from None
    except (URLError, TimeoutError, json.JSONDecodeError):
        raise ClassificationError(
            f"read-only query to {urlparse(url).hostname} failed"
        ) from None
    if not isinstance(body, dict):
        raise ClassificationError("read-only query returned a malformed response")
    return body


def _fetch_secret(name: str) -> str:
    try:
        result = subprocess.run(
            ["fleet", "secrets", "get", name],
            capture_output=True,
            check=False,
            text=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError):
        raise ClassificationError(f"Fleet secret resolver failed for {name}") from None
    value = result.stdout.strip()
    if result.returncode != 0 or not value:
        raise ClassificationError(f"required Fleet secret is unavailable: {name}")
    return value


def _d1_rows(body: dict[str, object]) -> list[Row]:
    result = body.get("result")
    if body.get("success") is not True or not isinstance(result, list) or not result:
        raise ClassificationError("D1 checkpoint query failed")
    first = result[0]
    rows = first.get("results") if isinstance(first, dict) else None
    if not isinstance(rows, list):
        raise ClassificationError("D1 checkpoint query returned malformed rows")
    decoded: list[Row] = []
    for row in rows:
        if not isinstance(row, dict):
            raise ClassificationError("D1 checkpoint query returned malformed rows")
        cells = tuple(
            row.get(key) for key in ("worker_id", "key", "value", "updated_at")
        )
        if not all(isinstance(cell, str) for cell in cells):
            raise ClassificationError("D1 checkpoint query returned malformed rows")
        decoded.append(cells)  # type: ignore[arg-type]
    return decoded


def _turso_rows(body: dict[str, object]) -> list[Row]:
    results = body.get("results")
    first = results[0] if isinstance(results, list) and results else None
    response = first.get("response") if isinstance(first, dict) else None
    result = response.get("result") if isinstance(response, dict) else None
    rows = result.get("rows") if isinstance(result, dict) else None
    if not isinstance(rows, list) or (
        isinstance(first, dict) and first.get("type") == "error"
    ):
        raise ClassificationError("Turso checkpoint query failed")
    decoded: list[Row] = []
    for row in rows:
        if not isinstance(row, list) or len(row) != 4:
            raise ClassificationError("Turso checkpoint query returned malformed rows")
        cells = tuple(
            cell.get("value") if isinstance(cell, dict) else None for cell in row
        )
        if not all(isinstance(cell, str) for cell in cells):
            raise ClassificationError("Turso checkpoint query returned malformed rows")
        decoded.append(cells)  # type: ignore[arg-type]
    return decoded


def _read_d1(token: str, post: Callable = _post_json) -> list[Row]:
    payload = {"sql": CHECKPOINT_QUERY, "params": []}
    return _d1_rows(post(D1_QUERY_URL, token, payload))


def _read_turso(token: str, post: Callable = _post_json) -> list[Row]:
    payload = {
        "requests": [
            {"type": "execute", "stmt": {"sql": CHECKPOINT_QUERY}},
            {"type": "close"},
        ]
    }
    return _turso_rows(post(TURSO_PIPELINE_URL, token, payload))


def build_report(
    secret_get: Callable[[str], str] = _fetch_secret,
    post: Callable = _post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    d1_rows = _read_d1(secret_get(D1_TOKEN_SECRET), post)
    turso_rows = _read_turso(secret_get(TURSO_TOKEN_SECRET), post)
    return {
        "schema": "fleet-queue-checkpoint-mismatch-classification/v1",
        "issue": "developing-today/code#22556",
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "identity_columns": ["worker_id", "key"],
        "compared_columns": ["value", "updated_at"],
        "sources": {"d1": "Cloudflare D1 API", "turso": "retained Turso source"},
        "counts": summarize_mismatches(d1_rows, turso_rows),
        "interpretation": (
            "Aggregate classification of shared checkpoint rows that differ byte-for-byte; "
            "JSON equality ignores object key order and insignificant whitespace, compares "
            "numbers by decimal value, and preserves JSON type and array order. Timestamp "
            "order compares parsed ISO-8601 instants. No row data is emitted and this does "
            "not authorize cutover."
        ),
    }


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    argparse.ArgumentParser(
        prog="queue_checkpoint_mismatch_classification.py", allow_abbrev=False
    ).parse_args(argv)
    return argparse.Namespace()


def main(argv: list[str] | None = None) -> int:
    parse_args(argv)
    try:
        print(json.dumps(build_report(), sort_keys=True, indent=2))
        return 0
    except (ClassificationError, OSError, ValueError) as error:
        print(f"queue-checkpoint-mismatch-classification: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
