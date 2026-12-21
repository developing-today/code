#!/usr/bin/env python3
"""Aggregate self-logged event-prune runs from D1 and retained Turso.

Usage: queue_event_prune_audit.py [--output PATH]
Exact CLI contract: accept only the optional output path; reject everything
else before Fleet secret lookup, network access, or filesystem writes. The
queries select aggregates from `events_pruned` markers only. No event IDs,
worker/task fields, details, or credentials are emitted.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path

_PARITY_PATH = Path(__file__).with_name("queue_state_parity.py")
_PARITY_SPEC = importlib.util.spec_from_file_location(
    "queue_state_parity", _PARITY_PATH
)
if _PARITY_SPEC is None or _PARITY_SPEC.loader is None:
    raise RuntimeError("queue_state_parity helper is unavailable")
parity = importlib.util.module_from_spec(_PARITY_SPEC)
_PARITY_SPEC.loader.exec_module(parity)

D1_ROUTE_STARTED_AT = "2026-11-26T13:23:00Z"
PRUNE_AGGREGATE_SQL = """SELECT
    COUNT(*) AS run_count,
    COALESCE(SUM(CAST(json_extract(detail, '$.deleted') AS INTEGER)), 0) AS deleted_total,
    MIN(created_at) AS first_run_at,
    MAX(created_at) AS last_run_at,
    COALESCE(SUM(CASE WHEN julianday(created_at) >= julianday('2026-11-26T13:23:00Z') THEN 1 ELSE 0 END), 0) AS runs_since_route,
    MIN(CAST(json_extract(detail, '$.keep_days') AS INTEGER)) AS min_keep_days,
    MAX(CAST(json_extract(detail, '$.keep_days') AS INTEGER)) AS max_keep_days
FROM events
WHERE kind = 'events_pruned'"""
_AGGREGATE_KEYS = (
    "run_count",
    "deleted_total",
    "first_run_at",
    "last_run_at",
    "runs_since_route",
    "min_keep_days",
    "max_keep_days",
)


class AuditError(RuntimeError):
    """Safe, value-free event-prune audit failure."""


def _count(value: object, name: str) -> int:
    if type(value) is int:
        result = value
    elif isinstance(value, str) and value.isdecimal():
        result = int(value)
    else:
        raise AuditError(f"prune aggregate returned an invalid {name}")
    if result < 0:
        raise AuditError(f"prune aggregate returned a negative {name}")
    return result


def _optional_keep_days(value: object, name: str) -> int | None:
    if value is None:
        return None
    result = _count(value, name)
    if not 1 <= result <= 3650:
        raise AuditError(f"prune aggregate returned out-of-range {name}")
    return result


def _timestamp(value: object, name: str) -> str | None:
    if value is None:
        return None
    if not isinstance(value, str):
        raise AuditError(f"prune aggregate returned an invalid {name}")
    try:
        datetime.fromisoformat(value[:-1] + "+00:00" if value.endswith("Z") else value)
    except ValueError:
        raise AuditError(f"prune aggregate returned an invalid {name}") from None
    return value


def _store_summary(row: dict[str, object], name: str) -> dict[str, object]:
    if set(row) != set(_AGGREGATE_KEYS):
        raise AuditError(f"{name} prune aggregate returned an unexpected row shape")
    run_count = _count(row["run_count"], f"{name} run count")
    deleted_total = _count(row["deleted_total"], f"{name} deleted total")
    runs_since_route = _count(row["runs_since_route"], f"{name} post-route run count")
    if runs_since_route > run_count:
        raise AuditError(f"{name} post-route run count exceeds total runs")
    first_run_at = _timestamp(row["first_run_at"], f"{name} first-run timestamp")
    last_run_at = _timestamp(row["last_run_at"], f"{name} last-run timestamp")
    min_keep_days = _optional_keep_days(
        row["min_keep_days"], f"{name} minimum keep_days"
    )
    max_keep_days = _optional_keep_days(
        row["max_keep_days"], f"{name} maximum keep_days"
    )
    if run_count == 0:
        if any(
            value is not None
            for value in (first_run_at, last_run_at, min_keep_days, max_keep_days)
        ):
            raise AuditError(f"{name} empty prune history has non-empty bounds")
    elif (
        first_run_at is None
        or last_run_at is None
        or min_keep_days is None
        or max_keep_days is None
    ):
        raise AuditError(f"{name} prune history is missing aggregate bounds")
    return {
        "run_count": run_count,
        "deleted_total": deleted_total,
        "first_run_at": first_run_at,
        "last_run_at": last_run_at,
        "runs_since_route": runs_since_route,
        "keep_days_min": min_keep_days,
        "keep_days_max": max_keep_days,
    }


def summarize_prune_aggregates(
    d1_row: dict[str, object], turso_row: dict[str, object]
) -> dict[str, object]:
    """Validate and label the two aggregate rows without exposing source rows."""
    return {
        "d1": _store_summary(d1_row, "D1"),
        "turso": _store_summary(turso_row, "Turso"),
    }


def _d1_aggregate(token: str, post: Callable) -> dict[str, object]:
    rows = parity._d1_results(
        post(parity.D1_QUERY_URL, token, {"sql": PRUNE_AGGREGATE_SQL, "params": []})
    )
    if len(rows) != 1:
        raise AuditError("D1 prune query returned an unexpected row count")
    return rows[0]


def _turso_aggregate(token: str, post: Callable) -> dict[str, object]:
    body = post(
        parity.TURSO_PIPELINE_URL,
        token,
        {
            "requests": [
                {"type": "execute", "stmt": {"sql": PRUNE_AGGREGATE_SQL}},
                {"type": "close"},
            ]
        },
    )
    rows = parity._turso_rows(body)
    if len(rows) != 1 or len(rows[0]) != len(_AGGREGATE_KEYS):
        raise AuditError("Turso prune query returned an unexpected row shape")
    return dict(zip(_AGGREGATE_KEYS, rows[0], strict=True))


def build_report(
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read the self-logged prune aggregates from both stores."""
    d1_token = secret_get(parity.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.TURSO_TOKEN_SECRET)
    d1_row = _d1_aggregate(d1_token, post)
    turso_row = _turso_aggregate(turso_token, post)
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "table": "events",
        "marker_kind": "events_pruned",
        "selected_fields": [
            "aggregate counts",
            "created_at bounds",
            "keep_days bounds",
        ],
        "route_started_at": D1_ROUTE_STARTED_AT,
        "stores": summarize_prune_aggregates(d1_row, turso_row),
        "interpretation": "Self-logged prune markers prove recorded invocations only within their retained history; they do not establish a complete lifetime history.",
    }


def _parse_args(argv: list[str]) -> Path | None:
    if not argv:
        return None
    if (
        len(argv) == 2
        and argv[0] == "--output"
        and argv[1]
        and not argv[1].startswith("-")
    ):
        return Path(argv[1])
    raise AuditError("usage: queue_event_prune_audit.py [--output PATH]")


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
    try:
        output_path = _parse_args(argv)
    except AuditError as exc:
        stderr.write(f"queue_event_prune_audit: {exc}\n")
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except (AuditError, parity.ParityError) as exc:
        stderr.write(f"queue_event_prune_audit: {exc}\n")
        return 1
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if output_path is None:
        stdout.write(rendered)
    else:
        output_path.write_text(rendered, encoding="utf-8")
        stdout.write(f"wrote {output_path}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
