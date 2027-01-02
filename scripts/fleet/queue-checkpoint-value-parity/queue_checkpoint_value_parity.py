#!/usr/bin/env python3
"""Read-only exact checkpoint-row comparison for D1 and retained Turso.

CLI contract: run with no arguments. Reject every other invocation before
secret lookup or network access. Row keys, values, and timestamps stay in
memory; output contains aggregate counts only.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Iterable, Mapping
from datetime import UTC, datetime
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


class CheckpointParityError(RuntimeError):
    """A safe, value-free query or decoding failure."""


Row = tuple[str, str, str, str]


def summarize_rows(
    d1_rows: Iterable[Row], turso_rows: Iterable[Row]
) -> dict[str, object]:
    """Compare exact stored rows; the oracle is composite-key map equality."""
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
    value_equal = sum(d1[key][0] == turso[key][0] for key in common)
    timestamp_equal = sum(d1[key][1] == turso[key][1] for key in common)
    row_equal = sum(d1[key] == turso[key] for key in common)
    return {
        "identity_columns": ["worker_id", "key"],
        "compared_columns": ["value", "updated_at"],
        "d1_count": len(d1),
        "turso_count": len(turso),
        "common_count": len(common),
        "d1_only_count": len(d1.keys() - turso.keys()),
        "turso_only_count": len(turso.keys() - d1.keys()),
        "value_equal_count": value_equal,
        "value_mismatch_count": len(common) - value_equal,
        "updated_at_equal_count": timestamp_equal,
        "updated_at_mismatch_count": len(common) - timestamp_equal,
        "full_row_equal_count": row_equal,
        "full_row_mismatch_count": len(common) - row_equal,
    }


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
        raise CheckpointParityError(
            f"read-only query to {urlparse(url).hostname} returned HTTP {error.code}"
        ) from None
    except (URLError, TimeoutError, json.JSONDecodeError):
        raise CheckpointParityError(
            f"read-only query to {urlparse(url).hostname} failed"
        ) from None
    if not isinstance(body, dict):
        raise CheckpointParityError("read-only query returned a malformed response")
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
        raise CheckpointParityError(
            f"Fleet secret resolver failed for {name}"
        ) from None
    value = result.stdout.strip()
    if result.returncode != 0 or not value:
        raise CheckpointParityError(f"required Fleet secret is unavailable: {name}")
    return value


def _d1_rows(body: Mapping[str, object]) -> list[Row]:
    if body.get("success") is not True:
        raise CheckpointParityError("D1 checkpoint query failed")
    result = body.get("result")
    if not isinstance(result, list) or not result or not isinstance(result[0], dict):
        raise CheckpointParityError("D1 checkpoint query returned no result set")
    rows = result[0].get("results")
    if not isinstance(rows, list):
        raise CheckpointParityError("D1 checkpoint query returned malformed rows")
    decoded: list[Row] = []
    for row in rows:
        if not isinstance(row, dict):
            raise CheckpointParityError("D1 checkpoint query returned malformed rows")
        fields = tuple(
            row.get(column) for column in ("worker_id", "key", "value", "updated_at")
        )
        if not all(isinstance(field, str) for field in fields):
            raise CheckpointParityError(
                "D1 checkpoint query returned malformed checkpoint rows"
            )
        decoded.append(fields)  # type: ignore[arg-type]
    return decoded


def _turso_rows(body: Mapping[str, object]) -> list[Row]:
    results = body.get("results")
    if not isinstance(results, list) or not results or not isinstance(results[0], dict):
        raise CheckpointParityError("Turso checkpoint query returned no result set")
    first = results[0]
    if first.get("type") == "error":
        raise CheckpointParityError("Turso checkpoint query failed")
    response = first.get("response")
    result = response.get("result") if isinstance(response, dict) else None
    rows = result.get("rows") if isinstance(result, dict) else None
    if not isinstance(rows, list):
        raise CheckpointParityError("Turso checkpoint query returned malformed rows")
    decoded: list[Row] = []
    for row in rows:
        if not isinstance(row, list) or len(row) != 4:
            raise CheckpointParityError(
                "Turso checkpoint query returned malformed rows"
            )
        fields = tuple(
            cell.get("value") if isinstance(cell, dict) else None for cell in row
        )
        if not all(isinstance(field, str) for field in fields):
            raise CheckpointParityError(
                "Turso checkpoint query returned malformed checkpoint rows"
            )
        decoded.append(fields)  # type: ignore[arg-type]
    return decoded


def _read_d1(token: str, post: Callable = _post_json) -> list[Row]:
    return _d1_rows(post(D1_QUERY_URL, token, {"sql": CHECKPOINT_QUERY, "params": []}))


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
    d1 = _read_d1(secret_get(D1_TOKEN_SECRET), post)
    turso = _read_turso(secret_get(TURSO_TOKEN_SECRET), post)
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "table": "checkpoints",
        **summarize_rows(d1, turso),
    }


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    argparse.ArgumentParser(
        prog="queue_checkpoint_value_parity.py", allow_abbrev=False
    ).parse_args(argv)
    return argparse.Namespace()


def main(argv: list[str] | None = None) -> int:
    parse_args(argv)
    try:
        print(json.dumps(build_report(), sort_keys=True, indent=2))
        return 0
    except (CheckpointParityError, OSError, ValueError) as error:
        print(f"queue-checkpoint-value-parity: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
