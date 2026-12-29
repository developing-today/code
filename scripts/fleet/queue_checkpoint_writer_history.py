#!/usr/bin/env python3
"""Classify D1/Turso checkpoint differences by known writer key family.

CLI contract: no options or positionals. Reject unexpected arguments before
secret lookup or network access. The command reads checkpoint identities,
values, and timestamps in memory but emits aggregate counts only; categories
describe known key families, not per-row provenance.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections import Counter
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

MAX_ROWS = 100_000
CHECKPOINT_SQL = (
    "SELECT worker_id, key, value, updated_at FROM checkpoints ORDER BY worker_id, key"
)
FIELDS = {"worker_id", "key", "value", "updated_at"}
WRITER_CATEGORIES = ("task_checkpoint", "label_sync", "unclassified")


class WriterHistoryError(RuntimeError):
    """A safe, value-free report failure."""


def _timestamp(value: str) -> datetime:
    try:
        parsed = datetime.fromisoformat(value)
    except ValueError:
        raise WriterHistoryError(
            "checkpoint query returned an invalid timestamp"
        ) from None
    if parsed.tzinfo is None:
        raise WriterHistoryError(
            "checkpoint query returned a timestamp without a timezone"
        )
    return parsed.astimezone(UTC)


def _writer_category(worker_id: str, key: str) -> str:
    if worker_id == "fleet-sweeper" and key == "labels_sync":
        return "label_sync"
    if key.startswith("task:") and key[5:].isdigit():
        return "task_checkpoint"
    return "unclassified"


def _validated_rows(
    rows: list[dict[str, object]], source: str
) -> dict[tuple[str, str], dict[str, str]]:
    values: dict[tuple[str, str], dict[str, str]] = {}
    for row in rows:
        if (
            not isinstance(row, dict)
            or set(row) != FIELDS
            or not all(isinstance(row[field], str) for field in FIELDS)
        ):
            raise WriterHistoryError(
                f"{source} checkpoint query returned a malformed row"
            )
        worker_id, key = row["worker_id"], row["key"]
        identity = (worker_id, key)
        if identity in values:
            raise WriterHistoryError(
                f"{source} checkpoint query returned a duplicate identity"
            )
        _timestamp(row["updated_at"])
        values[identity] = {
            "value": row["value"],
            "updated_at": row["updated_at"],
        }
    if len(values) > MAX_ROWS:
        raise WriterHistoryError(f"{source} checkpoint scan exceeded the row bound")
    return values


def summarize_writer_history(
    d1_rows: list[dict[str, object]], turso_rows: list[dict[str, object]]
) -> dict[str, object]:
    """Compare exact snapshots with the identity-map equality oracle."""
    d1 = _validated_rows(d1_rows, "D1")
    turso = _validated_rows(turso_rows, "Turso")
    common = d1.keys() & turso.keys()
    groups = {
        category: Counter(
            {
                "shared_rows": 0,
                "value_mismatch": 0,
                "timestamp_mismatch": 0,
                "d1_newer": 0,
                "turso_newer": 0,
                "timestamp_equal": 0,
            }
        )
        for category in WRITER_CATEGORIES
    }
    exact_rows = 0

    for worker_id, key in common:
        d1_row, turso_row = d1[(worker_id, key)], turso[(worker_id, key)]
        group = groups[_writer_category(worker_id, key)]
        group["shared_rows"] += 1
        value_differs = d1_row["value"] != turso_row["value"]
        d1_time = _timestamp(d1_row["updated_at"])
        turso_time = _timestamp(turso_row["updated_at"])
        timestamp_differs = d1_time != turso_time
        group["value_mismatch"] += value_differs
        group["timestamp_mismatch"] += timestamp_differs
        group["d1_newer"] += d1_time > turso_time
        group["turso_newer"] += turso_time > d1_time
        group["timestamp_equal"] += d1_time == turso_time
        exact_rows += not value_differs and not timestamp_differs

    return {
        "d1_rows": len(d1),
        "turso_rows": len(turso),
        "common_rows": len(common),
        "d1_only_rows": len(d1.keys() - turso.keys()),
        "turso_only_rows": len(turso.keys() - d1.keys()),
        "exact_shared_rows": exact_rows,
        "writer_categories": {
            name: dict(sorted(groups[name].items())) for name in WRITER_CATEGORIES
        },
    }


def _d1_rows(token: str, post: Callable) -> list[dict[str, object]]:
    rows = parity._read_d1(CHECKPOINT_SQL, token, post)
    _validated_rows(rows, "D1")
    return rows


def _turso_rows(token: str, post: Callable) -> list[dict[str, object]]:
    raw_rows = parity._read_turso(CHECKPOINT_SQL, token, post)
    rows: list[dict[str, object]] = []
    for row in raw_rows:
        if len(row) != 4:
            raise WriterHistoryError("Turso checkpoint query returned a malformed row")
        rows.append(
            dict(zip(("worker_id", "key", "value", "updated_at"), row, strict=True))
        )
    _validated_rows(rows, "Turso")
    return rows


def build_report(
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    started_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
    d1_token = secret_get(parity.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.TURSO_TOKEN_SECRET)
    d1_rows = _d1_rows(d1_token, post)
    turso_rows = _turso_rows(turso_token, post)
    finished_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
    return {
        "schema": "fleet-queue-checkpoint-writer-history/v1",
        "issue": "developing-today/code#22556",
        "checked_at": checked_at or finished_at,
        "snapshot_started_at": started_at,
        "snapshot_finished_at": finished_at,
        "sources": {"d1": "Cloudflare D1 API", "turso": "retained Turso source"},
        "table": "checkpoints",
        "read_only": True,
        "values_read": True,
        "values_emitted": False,
        "identity_emitted": False,
        "writer_mapping": {
            "task_checkpoint": "task:<id> keys written by checkpoint_task",
            "label_sync": "fleet-sweeper/labels_sync written by the label sweep",
            "unclassified": "no writer mapping established by this report",
        },
        "interpretation": (
            "Groups identify code paths from checkpoint key families; they do not prove "
            "which process wrote an individual row. Counts do not explain every delta "
            "or authorize cutover."
        ),
        **summarize_writer_history(d1_rows, turso_rows),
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
        stderr.write("usage: queue_checkpoint_writer_history.py (no arguments)\n")
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except (WriterHistoryError, parity.ParityError) as exc:
        stderr.write(f"queue_checkpoint_writer_history: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
