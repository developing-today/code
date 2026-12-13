#!/usr/bin/env python3
"""Read-only checkpoint-key identity comparison for D1 and retained Turso.

CLI contract: exactly `queue_checkpoint_identity.py` with no arguments.
Reject all other arguments before secret lookup, network access, or file writes.
The output contains aggregate counts only; checkpoint values and identities stay
in memory and are never emitted.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Iterable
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
CHECKPOINT_QUERY = "SELECT worker_id, key FROM checkpoints ORDER BY worker_id, key"


class CheckpointIdentityError(RuntimeError):
    """A safe, value-free query or decoding failure."""


def summarize_keys(
    d1_keys: Iterable[tuple[str, str]], turso_keys: Iterable[tuple[str, str]]
) -> dict[str, object]:
    """Summarize primary-key overlap; the oracle is exact tuple-set arithmetic."""
    d1_list = list(d1_keys)
    turso_list = list(turso_keys)
    for rows in (d1_list, turso_list):
        if any(
            not isinstance(row, tuple)
            or len(row) != 2
            or any(not isinstance(value, str) for value in row)
            for row in rows
        ):
            raise ValueError("checkpoint identity row is malformed")
    d1 = set(d1_list)
    turso = set(turso_list)
    if len(d1) != len(d1_list) or len(turso) != len(turso_list):
        raise ValueError("duplicate checkpoint identity")
    common = d1 & turso
    return {
        "identity_columns": ["worker_id", "key"],
        "d1_count": len(d1),
        "turso_count": len(turso),
        "common_count": len(common),
        "d1_only_count": len(d1 - turso),
        "turso_only_count": len(turso - d1),
    }


def _post_json(
    url: str, token: str, payload: dict[str, object]
) -> dict[str, object]:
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
            data = json.loads(response.read())
    except HTTPError as error:
        raise CheckpointIdentityError(
            f"read-only query to {urlparse(url).hostname} returned HTTP {error.code}"
        ) from None
    except (URLError, TimeoutError, json.JSONDecodeError):
        raise CheckpointIdentityError(
            f"read-only query to {urlparse(url).hostname} failed"
        ) from None
    if not isinstance(data, dict):
        raise CheckpointIdentityError("read-only query returned a malformed response")
    return data


def _fetch_secret(name: str) -> str:
    """Resolve credentials by name without putting values in argv or logs."""
    try:
        result = subprocess.run(
            ["fleet", "secrets", "get", name],
            capture_output=True,
            check=False,
            text=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError):
        raise CheckpointIdentityError(f"Fleet secret resolver failed for {name}") from None
    value = result.stdout.strip()
    if result.returncode != 0 or not value:
        raise CheckpointIdentityError(f"required Fleet secret is unavailable: {name}")
    return value


def _d1_keys(body: dict[str, object]) -> list[tuple[str, str]]:
    if body.get("success") is not True:
        raise CheckpointIdentityError("D1 checkpoint query failed")
    result = body.get("result")
    if not isinstance(result, list) or not result or not isinstance(result[0], dict):
        raise CheckpointIdentityError("D1 checkpoint query returned no result set")
    rows = result[0].get("results")
    if not isinstance(rows, list):
        raise CheckpointIdentityError("D1 checkpoint query returned malformed rows")
    keys: list[tuple[str, str]] = []
    for row in rows:
        if not isinstance(row, dict):
            raise CheckpointIdentityError("D1 checkpoint query returned malformed rows")
        worker_id, key = row.get("worker_id"), row.get("key")
        if not isinstance(worker_id, str) or not isinstance(key, str):
            raise CheckpointIdentityError("D1 checkpoint query returned malformed keys")
        keys.append((worker_id, key))
    return keys


def _turso_keys(body: dict[str, object]) -> list[tuple[str, str]]:
    results = body.get("results")
    if not isinstance(results, list) or not results or not isinstance(results[0], dict):
        raise CheckpointIdentityError("Turso checkpoint query returned no result set")
    first = results[0]
    if first.get("type") == "error":
        raise CheckpointIdentityError("Turso checkpoint query failed")
    response = first.get("response")
    result = response.get("result") if isinstance(response, dict) else None
    rows = result.get("rows") if isinstance(result, dict) else None
    if not isinstance(rows, list):
        raise CheckpointIdentityError("Turso checkpoint query returned malformed rows")
    keys: list[tuple[str, str]] = []
    for row in rows:
        if not isinstance(row, list) or len(row) != 2:
            raise CheckpointIdentityError("Turso checkpoint query returned malformed rows")
        values = [cell.get("value") if isinstance(cell, dict) else None for cell in row]
        if not all(isinstance(value, str) for value in values):
            raise CheckpointIdentityError("Turso checkpoint query returned malformed keys")
        keys.append((values[0], values[1]))
    return keys


def _read_d1(
    token: str, post: Callable = _post_json
) -> list[tuple[str, str]]:
    body = post(D1_QUERY_URL, token, {"sql": CHECKPOINT_QUERY, "params": []})
    return _d1_keys(body)


def _read_turso(
    token: str, post: Callable = _post_json
) -> list[tuple[str, str]]:
    payload = {
        "requests": [
            {"type": "execute", "stmt": {"sql": CHECKPOINT_QUERY}},
            {"type": "close"},
        ]
    }
    return _turso_keys(post(TURSO_PIPELINE_URL, token, payload))


def build_report(
    secret_get: Callable[[str], str] = _fetch_secret,
    post: Callable = _post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read checkpoint primary keys from both stores and return counts only."""
    d1_token = secret_get(D1_TOKEN_SECRET)
    turso_token = secret_get(TURSO_TOKEN_SECRET)
    report = summarize_keys(_read_d1(d1_token, post), _read_turso(turso_token, post))
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "table": "checkpoints",
        **report,
    }


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="queue_checkpoint_identity.py")
    parser.parse_args(argv)
    return argparse.Namespace()


def main(argv: list[str] | None = None) -> int:
    parse_args(argv)
    try:
        print(json.dumps(build_report(), sort_keys=True, indent=2))
        return 0
    except (CheckpointIdentityError, OSError, ValueError) as error:
        print(f"queue-checkpoint-identity: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
