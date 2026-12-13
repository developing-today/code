#!/usr/bin/env python3
"""Compare read-only event identities in D1 and retained Turso.

Usage: queue_event_identity.py
Exact CLI contract: no options or positionals; reject unexpected arguments
before Fleet secret lookup, network access, or filesystem writes. It resolves
only the existing named D1 and Turso Fleet secrets, pages `SELECT id,
created_at` at or below each store's captured max event ID, and emits aggregate
identity/cutover/retention-eligibility counts only. Event IDs, event details, and credentials
are never written to the report.
"""

from __future__ import annotations

import importlib.util
import json
import re
import sys
from collections.abc import Callable, Iterable
from datetime import UTC, datetime, timedelta
from pathlib import Path

_PARITY_PATH = Path(__file__).with_name("queue_state_parity.py")
_PARITY_SPEC = importlib.util.spec_from_file_location(
    "queue_state_parity", _PARITY_PATH
)
if _PARITY_SPEC is None or _PARITY_SPEC.loader is None:
    raise RuntimeError("queue_state_parity helper is unavailable")
parity = importlib.util.module_from_spec(_PARITY_SPEC)
_PARITY_SPEC.loader.exec_module(parity)

D1_ROUTE_STARTED_AT = datetime.fromisoformat("2026-11-26T13:23:00+00:00")
CUTOVER_MERGED_AT = datetime.fromisoformat("2026-11-26T13:29:38+00:00")
EVENT_RETENTION_DAYS = 30
PAGE_SIZE = 10_000
MAX_PAGES = 1_000
INTEGER_TEXT = re.compile(r"^[0-9]+$")


class EventIdentityError(RuntimeError):
    """A safe, value-free event identity report failure."""


def _parse_event_id(value: object) -> int:
    if type(value) is int:
        event_id = value
    elif isinstance(value, str) and INTEGER_TEXT.fullmatch(value):
        event_id = int(value)
    else:
        raise EventIdentityError("event query returned a malformed integer ID")
    if event_id <= 0:
        raise EventIdentityError("event query returned a non-positive ID")
    return event_id


def _parse_timestamp(value: object) -> tuple[datetime | None, str]:
    if not isinstance(value, str):
        raise EventIdentityError("event query returned a malformed timestamp")
    try:
        parsed = datetime.fromisoformat(
            value[:-1] + "+00:00" if value.endswith("Z") else value
        )
    except ValueError:
        raise EventIdentityError("event query returned an invalid timestamp") from None
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        # Preserve the value for exact same-format comparisons, but do not
        # infer a timezone for cutover attribution from historical SQLite text.
        return None, value
    return parsed.astimezone(UTC), value


def _event_map(
    rows: Iterable[dict[str, object]], source: str
) -> dict[int, tuple[datetime | None, str]]:
    events: dict[int, tuple[datetime | None, str]] = {}
    for row in rows:
        if not isinstance(row, dict) or set(row) != {"id", "created_at"}:
            raise EventIdentityError(f"{source} event query returned a malformed row")
        event_id = _parse_event_id(row["id"])
        if event_id in events:
            raise EventIdentityError(f"{source} event query returned a duplicate ID")
        events[event_id] = _parse_timestamp(row["created_at"])
    return events


def _period(timestamp: tuple[datetime | None, str]) -> str:
    instant, _raw = timestamp
    if instant is None:
        return "timezone_unknown"
    if instant < D1_ROUTE_STARTED_AT:
        return "before_route"
    if instant < CUTOVER_MERGED_AT:
        return "transition_window"
    return "at_or_after_merge"


def _period_counts(
    events: dict[int, tuple[datetime | None, str]], selected_ids: set[int]
) -> dict[str, int]:
    counts = {
        "before_route": 0,
        "transition_window": 0,
        "at_or_after_merge": 0,
        "timezone_unknown": 0,
    }
    for event_id in selected_ids:
        counts[_period(events[event_id])] += 1
    return counts


def _retention_bucket(timestamp: tuple[datetime | None, str], cutoff: datetime) -> str:
    instant, _raw = timestamp
    if instant is None:
        return "timezone_unknown"
    if instant < cutoff:
        return "older_than_nominal_retention"
    return "within_nominal_retention"


def _retention_counts(
    events: dict[int, tuple[datetime | None, str]],
    selected_ids: set[int],
    cutoff: datetime,
) -> dict[str, int]:
    counts = {
        "older_than_nominal_retention": 0,
        "within_nominal_retention": 0,
        "timezone_unknown": 0,
    }
    for event_id in selected_ids:
        counts[_retention_bucket(events[event_id], cutoff)] += 1
    return counts


def summarize_event_rows(
    d1_rows: Iterable[dict[str, object]],
    turso_rows: Iterable[dict[str, object]],
    retention_cutoff_at: datetime,
) -> dict[str, object]:
    """Compare event-ID sets and partition one-sided rows by cutover and age."""
    if retention_cutoff_at.tzinfo is None or retention_cutoff_at.utcoffset() is None:
        raise EventIdentityError("retention cutoff must be timezone-aware")
    retention_cutoff_at = retention_cutoff_at.astimezone(UTC)
    d1_events = _event_map(d1_rows, "D1")
    turso_events = _event_map(turso_rows, "Turso")
    d1_ids, turso_ids = set(d1_events), set(turso_events)
    common_ids = d1_ids & turso_ids
    d1_only_ids = d1_ids - turso_ids
    turso_only_ids = turso_ids - d1_ids
    comparable_common_ids = {
        event_id
        for event_id in common_ids
        if d1_events[event_id][0] is not None and turso_events[event_id][0] is not None
    }
    return {
        "d1_rows": len(d1_ids),
        "turso_rows": len(turso_ids),
        "common_ids": len(common_ids),
        "d1_only_ids": len(d1_only_ids),
        "turso_only_ids": len(turso_only_ids),
        "d1_only_by_created_at": _period_counts(d1_events, d1_only_ids),
        "turso_only_by_created_at": _period_counts(turso_events, turso_only_ids),
        "d1_only_by_retention_age": _retention_counts(
            d1_events, d1_only_ids, retention_cutoff_at
        ),
        "turso_only_by_retention_age": _retention_counts(
            turso_events, turso_only_ids, retention_cutoff_at
        ),
        "common_created_at_comparable": len(comparable_common_ids),
        "common_created_at_timezone_unknown": len(common_ids - comparable_common_ids),
        "common_created_at_mismatches": sum(
            d1_events[event_id][0] != turso_events[event_id][0]
            for event_id in comparable_common_ids
        ),
    }


def _parse_max_id(value: object, source: str) -> int:
    if type(value) is int:
        maximum = value
    elif isinstance(value, str) and INTEGER_TEXT.fullmatch(value):
        maximum = int(value)
    else:
        raise EventIdentityError(f"{source} max-ID query returned a malformed value")
    if maximum < 0:
        raise EventIdentityError(f"{source} max-ID query returned a negative value")
    return maximum


def _watermark_d1(token: str, post: Callable) -> tuple[int, int]:
    sql = "SELECT COUNT(*) AS row_count, COALESCE(MAX(id), 0) AS max_id FROM events"
    rows = parity._d1_results(
        post(parity.D1_QUERY_URL, token, {"sql": sql, "params": []})
    )
    if len(rows) != 1:
        raise EventIdentityError("D1 watermark query returned an unexpected row count")
    row_count = _parse_max_id(rows[0].get("row_count"), "D1 row count")
    max_id = _parse_max_id(rows[0].get("max_id"), "D1 max ID")
    return row_count, max_id


def _watermark_turso(token: str, post: Callable) -> tuple[int, int]:
    sql = "SELECT COUNT(*) AS row_count, COALESCE(MAX(id), 0) AS max_id FROM events"
    body = post(
        parity.TURSO_PIPELINE_URL,
        token,
        {
            "requests": [
                {"type": "execute", "stmt": {"sql": sql}},
                {"type": "close"},
            ]
        },
    )
    rows = parity._turso_rows(body)
    if len(rows) != 1 or len(rows[0]) != 2:
        raise EventIdentityError(
            "Turso watermark query returned an unexpected row shape"
        )
    row_count = _parse_max_id(rows[0][0], "Turso row count")
    max_id = _parse_max_id(rows[0][1], "Turso max ID")
    return row_count, max_id


def _page_sql(after_id: int, max_id: int, page_size: int) -> str:
    if type(after_id) is not int or type(max_id) is not int:
        raise EventIdentityError("event pagination bounds must be integers")
    if after_id < 0 or max_id < after_id or not 1 <= page_size <= PAGE_SIZE:
        raise EventIdentityError("event pagination bounds are outside the safe range")
    return (
        "SELECT id, created_at FROM events "
        f"WHERE id > {after_id} AND id <= {max_id} "
        f"ORDER BY id LIMIT {page_size}"
    )


def _d1_event_rows(
    expected_rows: int, max_id: int, token: str, post: Callable, page_size: int
) -> tuple[list[dict[str, object]], int]:
    all_rows: list[dict[str, object]] = []
    cursor = 0
    pages = 0
    while cursor < max_id:
        if pages >= MAX_PAGES:
            raise EventIdentityError("D1 event scan exceeded the page safety bound")
        sql = _page_sql(cursor, max_id, page_size)
        rows = parity._d1_results(
            post(parity.D1_QUERY_URL, token, {"sql": sql, "params": []})
        )
        if not rows:
            break
        page = _event_map(rows, "D1")
        last_id = max(page, default=0)
        if last_id <= cursor:
            raise EventIdentityError("D1 event scan did not advance its cursor")
        if list(page) != sorted(page):
            raise EventIdentityError("D1 event page was not ordered by ID")
        all_rows.extend(
            {"id": event_id, "created_at": timestamp[1]}
            for event_id, timestamp in page.items()
        )
        cursor = last_id
        pages += 1
        if len(rows) < page_size:
            break
    if max_id and (not all_rows or max(row["id"] for row in all_rows) != max_id):
        raise EventIdentityError("D1 event scan did not include its captured max ID")
    if len(all_rows) != expected_rows:
        raise EventIdentityError("D1 event row count changed while scanning")
    return all_rows, pages


def _turso_event_rows(
    expected_rows: int, max_id: int, token: str, post: Callable, page_size: int
) -> tuple[list[dict[str, object]], int]:
    all_rows: list[dict[str, object]] = []
    cursor = 0
    pages = 0
    while cursor < max_id:
        if pages >= MAX_PAGES:
            raise EventIdentityError("Turso event scan exceeded the page safety bound")
        sql = _page_sql(cursor, max_id, page_size)
        body = post(
            parity.TURSO_PIPELINE_URL,
            token,
            {
                "requests": [
                    {"type": "execute", "stmt": {"sql": sql}},
                    {"type": "close"},
                ]
            },
        )
        rows = parity._turso_rows(body)
        if not rows:
            break
        page_rows: list[dict[str, object]] = []
        for row in rows:
            if len(row) != 2:
                raise EventIdentityError("Turso event page returned a malformed row")
            page_rows.append({"id": row[0], "created_at": row[1]})
        page = _event_map(page_rows, "Turso")
        last_id = max(page, default=0)
        if last_id <= cursor:
            raise EventIdentityError("Turso event scan did not advance its cursor")
        if list(page) != sorted(page):
            raise EventIdentityError("Turso event page was not ordered by ID")
        all_rows.extend(
            {"id": event_id, "created_at": timestamp[1]}
            for event_id, timestamp in page.items()
        )
        cursor = last_id
        pages += 1
        if len(rows) < page_size:
            break
    if max_id and (not all_rows or max(row["id"] for row in all_rows) != max_id):
        raise EventIdentityError("Turso event scan did not include its captured max ID")
    if len(all_rows) != expected_rows:
        raise EventIdentityError("Turso event row count changed while scanning")
    return all_rows, pages


def build_report(
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    checked_at: str | None = None,
    snapshot_started_at: str | None = None,
    page_size: int = PAGE_SIZE,
) -> dict[str, object]:
    """Capture bounded event identity snapshots and nominal retention buckets."""
    if type(page_size) is not int or not 1 <= page_size <= PAGE_SIZE:
        raise EventIdentityError("page size is outside the safe bound")
    snapshot_started = datetime.now(UTC)
    if snapshot_started_at is not None:
        parsed_snapshot, _raw = _parse_timestamp(snapshot_started_at)
        if parsed_snapshot is None:
            raise EventIdentityError("snapshot start must be timezone-aware")
        snapshot_started = parsed_snapshot
    snapshot_started_at = snapshot_started.isoformat().replace("+00:00", "Z")
    retention_cutoff_at = snapshot_started - timedelta(days=EVENT_RETENTION_DAYS)
    d1_token = secret_get(parity.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.TURSO_TOKEN_SECRET)
    d1_watermark_rows, d1_max_id = _watermark_d1(d1_token, post)
    d1_watermark_captured_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
    turso_watermark_rows, turso_max_id = _watermark_turso(turso_token, post)
    turso_watermark_captured_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
    d1_rows, d1_pages = _d1_event_rows(
        d1_watermark_rows, d1_max_id, d1_token, post, page_size
    )
    turso_rows, turso_pages = _turso_event_rows(
        turso_watermark_rows, turso_max_id, turso_token, post, page_size
    )
    report = summarize_event_rows(
        d1_rows, turso_rows, retention_cutoff_at=retention_cutoff_at
    )
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "table": "events",
        "selected_columns": ["id", "created_at"],
        "snapshot_bound": "per-store count and max ID captured together before paging; fail on row-count drift",
        "snapshot_started_at": snapshot_started_at,
        "event_retention_default_days": EVENT_RETENTION_DAYS,
        "nominal_retention_cutoff_at": retention_cutoff_at.isoformat().replace(
            "+00:00", "Z"
        ),
        "retention_interpretation": "nominal age eligibility only; not evidence of an actual prune invocation",
        "d1_watermark_captured_at": d1_watermark_captured_at,
        "d1_watermark_rows": d1_watermark_rows,
        "turso_watermark_captured_at": turso_watermark_captured_at,
        "turso_watermark_rows": turso_watermark_rows,
        "d1_database_id": parity.D1_DATABASE_ID,
        "turso_database": parity.TURSO_DATABASE,
        "route_started_at": D1_ROUTE_STARTED_AT.isoformat().replace("+00:00", "Z"),
        "cutover_merged_at": CUTOVER_MERGED_AT.isoformat().replace("+00:00", "Z"),
        "d1_pages": d1_pages,
        "turso_pages": turso_pages,
        **report,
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
        stderr.write("usage: queue_event_identity.py (no arguments)\n")
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except (EventIdentityError, parity.ParityError) as exc:
        stderr.write(f"queue_event_identity: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
