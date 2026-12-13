#!/usr/bin/env python3
"""Read-only lease-row comparison for D1 and retained Turso queue stores.

Usage: queue_lease_parity.py
Exact CLI contract: no flags or positionals; unexpected arguments are a
usage error before Fleet secret lookup or network access. Credentials are
resolved by name through `fleet secrets`. The query reads only lease fields;
output contains aggregate overlap and field-mismatch counts, never row values.
"""

from __future__ import annotations

import json
import subprocess
import sys
from collections.abc import Callable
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
TURSO_PIPELINE_URL = "https://fleet-queue-dezren39.aws-us-east-1.turso.io/v2/pipeline"
D1_TOKEN_SECRET = "cloudflare.api-token-day-to-day"
TURSO_TOKEN_SECRET = "turso.fleet-queue-rw-token"
LEASE_FIELDS = ("worker_id", "lease_until", "heartbeat_at")
LEASE_QUERY = (
    "SELECT task_id, worker_id, lease_until, heartbeat_at FROM leases ORDER BY task_id"
)


class LeaseParityError(RuntimeError):
    """A safe, value-free report failure."""


def _lease_map(rows: list[dict[str, object]]) -> dict[int, dict[str, object]]:
    """Index lease rows by task id; duplicate ids violate the table key oracle."""
    out: dict[int, dict[str, object]] = {}
    for row in rows:
        task_id = row.get("task_id")
        if not isinstance(task_id, int) or isinstance(task_id, bool):
            raise LeaseParityError("lease query returned a malformed task id")
        if task_id in out:
            raise LeaseParityError("lease query returned a duplicate task id")
        if any(not isinstance(row.get(field), str) for field in LEASE_FIELDS):
            raise LeaseParityError("lease query returned a malformed lease field")
        out[task_id] = {field: row[field] for field in LEASE_FIELDS}
    return out


def compare_rows(
    d1_rows: list[dict[str, object]], turso_rows: list[dict[str, object]]
) -> dict[str, object]:
    """Compare exact keyed lease state; the oracle is task_id and each field."""
    d1 = _lease_map(d1_rows)
    turso = _lease_map(turso_rows)
    common = set(d1) & set(turso)
    return {
        "d1_row_count": len(d1),
        "turso_row_count": len(turso),
        "common_task_ids": len(common),
        "d1_only_task_ids": len(d1) - len(common),
        "turso_only_task_ids": len(turso) - len(common),
        "field_mismatches": {
            field: sum(
                d1[task_id][field] != turso[task_id][field] for task_id in common
            )
            for field in LEASE_FIELDS
        },
    }


def _fetch_secret(name: str) -> str:
    """Resolve a named secret without putting its value in argv or logs."""
    try:
        result = subprocess.run(
            ["fleet", "secrets", "get", name],
            capture_output=True,
            check=False,
            text=True,
        )
    except OSError:
        raise LeaseParityError(
            f"Fleet secret resolver is unavailable for {name}"
        ) from None
    value = result.stdout.strip()
    if result.returncode != 0 or not value:
        raise LeaseParityError(f"required Fleet secret is unavailable: {name}")
    return value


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
        with urlopen(request, timeout=30) as response:
            data = json.loads(response.read())
    except HTTPError as exc:
        raise LeaseParityError(
            f"read-only query to {urlparse(url).hostname} returned HTTP {exc.code}"
        ) from None
    except (URLError, TimeoutError, json.JSONDecodeError):
        raise LeaseParityError(
            f"read-only query to {urlparse(url).hostname} transport or JSON response failed"
        ) from None
    if not isinstance(data, dict):
        raise LeaseParityError("read-only query returned a non-object response")
    return data


def _read_d1(token: str, post: Callable) -> list[dict[str, object]]:
    body = post(D1_QUERY_URL, token, {"sql": LEASE_QUERY, "params": []})
    if body.get("success") is not True:
        raise LeaseParityError("D1 lease query failed; check D1 access")
    result = body.get("result")
    rows = (
        result[0].get("results")
        if isinstance(result, list) and result and isinstance(result[0], dict)
        else None
    )
    if not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
        raise LeaseParityError("D1 lease query returned a malformed row set")
    return rows


def _read_turso(token: str, post: Callable) -> list[dict[str, object]]:
    body = post(
        TURSO_PIPELINE_URL,
        token,
        {
            "requests": [
                {"type": "execute", "stmt": {"sql": LEASE_QUERY}},
                {"type": "close"},
            ]
        },
    )
    results = body.get("results")
    first = results[0] if isinstance(results, list) and results else None
    response = (
        first.get("response")
        if isinstance(first, dict) and first.get("type") == "ok"
        else None
    )
    result = response.get("result") if isinstance(response, dict) else None
    columns = result.get("cols") if isinstance(result, dict) else None
    rows = result.get("rows") if isinstance(result, dict) else None
    if not isinstance(columns, list) or not isinstance(rows, list):
        raise LeaseParityError("Turso lease query returned a malformed result set")
    names = [
        column.get("name") if isinstance(column, dict) else None for column in columns
    ]
    if names != ["task_id", *LEASE_FIELDS]:
        raise LeaseParityError("Turso lease query returned unexpected columns")
    out = []
    for row in rows:
        if not isinstance(row, list) or len(row) != len(names):
            raise LeaseParityError("Turso lease query returned a malformed row")
        values = [cell.get("value") if isinstance(cell, dict) else None for cell in row]
        try:
            task_id = int(values[0])
        except (TypeError, ValueError):
            raise LeaseParityError(
                "Turso lease query returned a malformed task id"
            ) from None
        out.append(
            {"task_id": task_id, **dict(zip(LEASE_FIELDS, values[1:], strict=True))}
        )
    return out


def build_report(
    secret_get: Callable[[str], str] = _fetch_secret,
    post: Callable = _post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read each store once; values stay in memory and are never emitted."""
    snapshot_started_at = checked_at or datetime.now(UTC).isoformat()
    d1_token = secret_get(D1_TOKEN_SECRET)
    turso_token = secret_get(TURSO_TOKEN_SECRET)
    d1_rows = _read_d1(d1_token, post)
    turso_rows = _read_turso(turso_token, post)
    return {
        "snapshot_started_at": snapshot_started_at,
        "table": "leases",
        "query": LEASE_QUERY,
        **compare_rows(d1_rows, turso_rows),
    }


def main(
    argv: list[str] | None = None,
    *,
    secret_get: Callable[[str], str] = _fetch_secret,
    post: Callable = _post_json,
    stdout=sys.stdout,
    stderr=sys.stderr,
) -> int:
    """Strict no-argument CLI; reject all extras before I/O."""
    args = sys.argv[1:] if argv is None else argv
    if args:
        stderr.write("usage: queue_lease_parity.py\n")
        return 2
    try:
        stdout.write(json.dumps(build_report(secret_get, post), sort_keys=True) + "\n")
    except LeaseParityError as exc:
        stderr.write(f"queue-lease-parity: {exc}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
