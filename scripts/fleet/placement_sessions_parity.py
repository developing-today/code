#!/usr/bin/env python3
"""Read-only placement_sessions key and scalar-field comparison for #22556.

Usage: placement_sessions_parity.py
Exact CLI contract: no flags or positionals; unexpected arguments are rejected
before Fleet secret lookup or network access. Output contains aggregate counts
and created_at date buckets only, never handles or full session records.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections import Counter
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path

_QUEUE_PARITY_PATH = Path(__file__).with_name("queue_state_parity.py")
_QUEUE_PARITY_SPEC = importlib.util.spec_from_file_location(
    "queue_state_parity", _QUEUE_PARITY_PATH
)
if _QUEUE_PARITY_SPEC is None or _QUEUE_PARITY_SPEC.loader is None:
    raise RuntimeError("queue_state_parity.py is unavailable")
_queue_parity = importlib.util.module_from_spec(_QUEUE_PARITY_SPEC)
_QUEUE_PARITY_SPEC.loader.exec_module(_queue_parity)

D1_TOKEN_SECRET = _queue_parity.D1_TOKEN_SECRET
TURSO_TOKEN_SECRET = _queue_parity.TURSO_TOKEN_SECRET
QUERY = (
    "SELECT handle, created_at, state, surface, run_id "
    "FROM placement_sessions ORDER BY handle"
)
FIELDS = ("created_at", "state", "surface", "run_id")


class ParityError(RuntimeError):
    """A safe, value-free comparison failure."""


def _canonical(value: object) -> str | None:
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, (str, int)):
        raise ParityError("placement_sessions contains a malformed scalar value")
    return str(value)


def _records_d1(rows: list[dict[str, object]]) -> dict[str, dict[str, str | None]]:
    records = {}
    for row in rows:
        handle = row.get("handle")
        if not isinstance(handle, str) or not handle:
            raise ParityError("D1 placement_sessions returned a malformed handle")
        if handle in records:
            raise ParityError("D1 placement_sessions returned duplicate handles")
        records[handle] = {field: _canonical(row.get(field)) for field in FIELDS}
    return records


def _records_turso(rows: list[list[object]]) -> dict[str, dict[str, str | None]]:
    records = {}
    for row in rows:
        if len(row) != 5:
            raise ParityError("Turso placement_sessions returned a malformed row")
        handle = row[0]
        if not isinstance(handle, str) or not handle:
            raise ParityError("Turso placement_sessions returned a malformed handle")
        if handle in records:
            raise ParityError("Turso placement_sessions returned duplicate handles")
        records[handle] = {
            field: _canonical(value)
            for field, value in zip(FIELDS, row[1:], strict=True)
        }
    return records


def _date_counts(records: dict[str, dict[str, str | None]]) -> dict[str, object]:
    days: Counter[str] = Counter()
    invalid = 0
    for record in records.values():
        created_at = record["created_at"]
        try:
            if created_at is None:
                raise ValueError
            normalized = (
                created_at[:-1] + "+00:00" if created_at.endswith("Z") else created_at
            )
            parsed = datetime.fromisoformat(normalized)
            if parsed.tzinfo is None:
                raise ValueError
        except ValueError:
            invalid += 1
            continue
        days[parsed.date().isoformat()] += 1
    return {"by_day": dict(sorted(days.items())), "invalid": invalid}


def compare_sessions(
    d1_rows: list[dict[str, object]], turso_rows: list[list[object]]
) -> dict[str, object]:
    """Compare exact handles and common scalar fields without exposing keys."""
    d1 = _records_d1(d1_rows)
    turso = _records_turso(turso_rows)
    d1_keys, turso_keys = set(d1), set(turso)
    common = d1_keys & turso_keys
    mismatches = {
        field: sum(d1[handle][field] != turso[handle][field] for handle in common)
        for field in FIELDS
    }
    d1_only = {handle: d1[handle] for handle in d1_keys - common}
    turso_only = {handle: turso[handle] for handle in turso_keys - common}
    return {
        "table": "placement_sessions",
        "d1_count": len(d1),
        "turso_count": len(turso),
        "common_handles": len(common),
        "d1_only_handles": len(d1_only),
        "turso_only_handles": len(turso_only),
        "common_field_mismatches": mismatches,
        "one_sided_created_at": {
            "d1_only": _date_counts(d1_only),
            "turso_only": _date_counts(turso_only),
        },
    }


def build_report(
    *,
    secret_get: Callable[[str], str] = _queue_parity._fetch_secret,
    d1_read: Callable = _queue_parity._read_d1,
    turso_read: Callable = _queue_parity._read_turso,
    post: Callable = _queue_parity._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read the two table snapshots and return an aggregate-only report."""
    d1_token = secret_get(D1_TOKEN_SECRET)
    turso_token = secret_get(TURSO_TOKEN_SECRET)
    d1_rows = d1_read(QUERY, d1_token, post)
    turso_rows = turso_read(QUERY, turso_token, post)
    report_time = checked_at or datetime.now(UTC).isoformat(timespec="seconds")
    return {
        "schema": "fleet-placement-sessions-parity/v1",
        "checked_at": report_time,
        "read_only": True,
        "comparison": compare_sessions(d1_rows, turso_rows),
    }


def main(
    argv: list[str] | None = None,
    *,
    secret_get: Callable[[str], str] = _queue_parity._fetch_secret,
    d1_read: Callable = _queue_parity._read_d1,
    turso_read: Callable = _queue_parity._read_turso,
    post: Callable = _queue_parity._post_json,
    stdout=None,
    stderr=None,
) -> int:
    argv = sys.argv[1:] if argv is None else argv
    stdout = sys.stdout if stdout is None else stdout
    stderr = sys.stderr if stderr is None else stderr
    if argv:
        print("usage: placement_sessions_parity.py", file=stderr)
        return 2
    try:
        report = build_report(
            secret_get=secret_get,
            d1_read=d1_read,
            turso_read=turso_read,
            post=post,
        )
    except ParityError as exc:
        print(str(exc), file=stderr)
        return 1
    print(json.dumps(report, indent=2, sort_keys=True), file=stdout)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
