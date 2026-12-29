#!/usr/bin/env python3
"""Summarize retained fleet-queue event-prune receipts in D1 and Turso.

Usage: queue_event_prune_receipts.py
Exact CLI contract: no options or positionals; reject unexpected arguments
before Fleet secret lookup, network access, or filesystem writes. Query only an
aggregate over `events` rows with kind `events_pruned`; never emit event IDs or
raw detail JSON. A receipt proves a recorded prune call, not row-level parity.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path

_IDENTITY_PATH = Path(__file__).with_name("queue_event_identity.py")
_IDENTITY_SPEC = importlib.util.spec_from_file_location(
    "queue_event_identity", _IDENTITY_PATH
)
if _IDENTITY_SPEC is None or _IDENTITY_SPEC.loader is None:
    raise RuntimeError("queue_event_identity helper is unavailable")
identity = importlib.util.module_from_spec(_IDENTITY_SPEC)
_IDENTITY_SPEC.loader.exec_module(identity)
parity = identity.parity

PRUNE_RECEIPT_SQL = """
SELECT
  COUNT(*) AS receipt_count,
  MIN(CASE WHEN json_valid(detail) = 1 THEN json_extract(detail, '$.cutoff') END)
    AS min_cutoff,
  MAX(CASE WHEN json_valid(detail) = 1 THEN json_extract(detail, '$.cutoff') END)
    AS max_cutoff,
  MIN(CASE WHEN json_valid(detail) = 1
      THEN CAST(json_extract(detail, '$.keep_days') AS INTEGER) END) AS min_keep_days,
  MAX(CASE WHEN json_valid(detail) = 1
      THEN CAST(json_extract(detail, '$.keep_days') AS INTEGER) END) AS max_keep_days,
  COALESCE(SUM(CASE WHEN json_valid(detail) = 1
      THEN CAST(json_extract(detail, '$.deleted') AS INTEGER) ELSE 0 END), 0)
    AS deleted_rows_reported_sum,
  COALESCE(SUM(
    CASE
      WHEN json_valid(detail) = 0 THEN 1
      WHEN json_type(detail, '$.cutoff') = 'text'
        AND json_type(detail, '$.keep_days') = 'integer'
        AND json_type(detail, '$.deleted') = 'integer'
      THEN 0
      ELSE 1
    END
  ), 0) AS incomplete_receipts,
  (SELECT created_at FROM events
   WHERE kind = 'events_pruned' ORDER BY id DESC LIMIT 1) AS latest_recorded_at,
  (SELECT CASE WHEN json_valid(detail) = 1
      THEN json_extract(detail, '$.cutoff') END FROM events
   WHERE kind = 'events_pruned' ORDER BY id DESC LIMIT 1) AS latest_cutoff,
  (SELECT CASE WHEN json_valid(detail) = 1
      THEN CAST(json_extract(detail, '$.keep_days') AS INTEGER) END FROM events
   WHERE kind = 'events_pruned' ORDER BY id DESC LIMIT 1) AS latest_keep_days,
  (SELECT CASE WHEN json_valid(detail) = 1
      THEN CAST(json_extract(detail, '$.deleted') AS INTEGER) END FROM events
   WHERE kind = 'events_pruned' ORDER BY id DESC LIMIT 1) AS latest_deleted
FROM events
WHERE kind = 'events_pruned'
""".strip()


class PruneReceiptError(RuntimeError):
    """A safe, value-free prune-receipt report failure."""


def _integer(value: object, field: str, *, nullable: bool = False) -> int | None:
    if value is None and nullable:
        return None
    if type(value) is int:
        parsed = value
    elif isinstance(value, str) and value.isascii() and value.isdigit():
        parsed = int(value)
    else:
        raise PruneReceiptError(f"prune receipt aggregate {field} is malformed")
    if parsed < 0:
        raise PruneReceiptError(f"prune receipt aggregate {field} is negative")
    return parsed


def _text(value: object, field: str) -> str | None:
    if value is None:
        return None
    if isinstance(value, str):
        return value
    raise PruneReceiptError(f"prune receipt aggregate {field} is malformed")


def _summary(row: dict[str, object], store: str) -> dict[str, object]:
    required = {
        "receipt_count",
        "min_cutoff",
        "max_cutoff",
        "min_keep_days",
        "max_keep_days",
        "deleted_rows_reported_sum",
        "incomplete_receipts",
        "latest_recorded_at",
        "latest_cutoff",
        "latest_keep_days",
        "latest_deleted",
    }
    if not isinstance(row, dict) or set(row) != required:
        raise PruneReceiptError(
            f"{store} prune receipt aggregate has a malformed shape"
        )
    return {
        "receipt_count": _integer(row["receipt_count"], "receipt_count"),
        "min_cutoff": _text(row["min_cutoff"], "min_cutoff"),
        "max_cutoff": _text(row["max_cutoff"], "max_cutoff"),
        "min_keep_days": _integer(row["min_keep_days"], "min_keep_days", nullable=True),
        "max_keep_days": _integer(row["max_keep_days"], "max_keep_days", nullable=True),
        "deleted_rows_reported_sum": _integer(
            row["deleted_rows_reported_sum"], "deleted_rows_reported_sum"
        ),
        "incomplete_receipts": _integer(
            row["incomplete_receipts"], "incomplete_receipts"
        ),
        "latest_recorded_at": _text(row["latest_recorded_at"], "latest_recorded_at"),
        "latest_cutoff": _text(row["latest_cutoff"], "latest_cutoff"),
        "latest_keep_days": _integer(
            row["latest_keep_days"], "latest_keep_days", nullable=True
        ),
        "latest_deleted": _integer(
            row["latest_deleted"], "latest_deleted", nullable=True
        ),
    }


def _query_d1(token: str, post: Callable) -> dict[str, object]:
    body = post(parity.D1_QUERY_URL, token, {"sql": PRUNE_RECEIPT_SQL, "params": []})
    rows = parity._d1_results(body)
    if len(rows) != 1:
        raise PruneReceiptError(
            "D1 prune receipt query returned an unexpected row count"
        )
    return _summary(rows[0], "D1")


def _query_turso(token: str, post: Callable) -> dict[str, object]:
    body = post(
        parity.TURSO_PIPELINE_URL,
        token,
        {
            "requests": [
                {"type": "execute", "stmt": {"sql": PRUNE_RECEIPT_SQL}},
                {"type": "close"},
            ]
        },
    )
    rows = parity._turso_rows(body)
    if len(rows) != 1 or len(rows[0]) != len(_FIELDS):
        raise PruneReceiptError(
            "Turso prune receipt query returned an unexpected row shape"
        )
    return _summary(dict(zip(_FIELDS, rows[0], strict=True)), "Turso")


_FIELDS = (
    "receipt_count",
    "min_cutoff",
    "max_cutoff",
    "min_keep_days",
    "max_keep_days",
    "deleted_rows_reported_sum",
    "incomplete_receipts",
    "latest_recorded_at",
    "latest_cutoff",
    "latest_keep_days",
    "latest_deleted",
)


def build_report(
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    d1_token = secret_get(parity.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.TURSO_TOKEN_SECRET)
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "scope": "events_pruned receipts only; aggregate fields only",
        "d1": _query_d1(d1_token, post),
        "turso": _query_turso(turso_token, post),
        "interpretation": "A retained receipt shows a prune call was recorded; it does not prove row-level parity or identify which event IDs were deleted.",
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
        stderr.write("usage: queue_event_prune_receipts.py (no arguments)\n")
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except (PruneReceiptError, parity.ParityError) as exc:
        stderr.write(f"queue_event_prune_receipts: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
