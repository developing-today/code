#!/usr/bin/env python3
"""Compare read-only checkpoint identities in D1 and retained Turso.

Usage: queue_checkpoint_identity.py
Exact CLI contract: no options or positionals; reject unexpected arguments
before Fleet secret lookup, network access, or filesystem writes. It resolves
the existing named D1 and Turso Fleet secrets, reads only checkpoints.worker_id
and checkpoints.key, and emits aggregate identity counts. Checkpoint values,
worker IDs, keys, and credentials are never written to the report.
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

TABLE = "checkpoints"
MAX_ROWS = 100_000


class CheckpointIdentityError(RuntimeError):
    """A safe, value-free checkpoint identity report failure."""


def _identity_set(rows: list[dict[str, object]], source: str) -> set[tuple[str, str]]:
    identities: set[tuple[str, str]] = set()
    for row in rows:
        if not isinstance(row, dict) or set(row) != {"worker_id", "key"}:
            raise CheckpointIdentityError(
                f"{source} checkpoint query returned a malformed row"
            )
        worker_id, key = row["worker_id"], row["key"]
        if not isinstance(worker_id, str) or not isinstance(key, str):
            raise CheckpointIdentityError(
                f"{source} checkpoint query returned a malformed identity"
            )
        identity = (worker_id, key)
        if identity in identities:
            raise CheckpointIdentityError(
                f"{source} checkpoint query returned a duplicate identity"
            )
        identities.add(identity)
    if len(identities) > MAX_ROWS:
        raise CheckpointIdentityError(
            f"{source} checkpoint scan exceeded the row bound"
        )
    return identities


def summarize_checkpoint_rows(
    d1_rows: list[dict[str, object]], turso_rows: list[dict[str, object]]
) -> dict[str, int]:
    """Compare composite primary keys; the oracle is exact Python set algebra."""
    d1_ids = _identity_set(d1_rows, "D1")
    turso_ids = _identity_set(turso_rows, "Turso")
    return {
        "d1_rows": len(d1_ids),
        "turso_rows": len(turso_ids),
        "common_identities": len(d1_ids & turso_ids),
        "d1_only_identities": len(d1_ids - turso_ids),
        "turso_only_identities": len(turso_ids - d1_ids),
    }


def _d1_checkpoint_rows(token: str, post: Callable) -> list[dict[str, object]]:
    body = post(
        parity.D1_QUERY_URL,
        token,
        {
            "sql": "SELECT worker_id, key FROM checkpoints ORDER BY worker_id, key",
            "params": [],
        },
    )
    rows = parity._d1_results(body)
    _identity_set(rows, "D1")
    return rows


def _turso_checkpoint_rows(token: str, post: Callable) -> list[dict[str, object]]:
    body = post(
        parity.TURSO_PIPELINE_URL,
        token,
        {
            "requests": [
                {
                    "type": "execute",
                    "stmt": {
                        "sql": (
                            "SELECT worker_id, key FROM checkpoints "
                            "ORDER BY worker_id, key"
                        )
                    },
                },
                {"type": "close"},
            ]
        },
    )
    rows = parity._turso_rows(body)
    converted: list[dict[str, object]] = []
    for row in rows:
        if len(row) != 2:
            raise CheckpointIdentityError(
                "Turso checkpoint query returned a malformed row"
            )
        converted.append({"worker_id": row[0], "key": row[1]})
    _identity_set(converted, "Turso")
    return converted


def build_report(
    secret_get: Callable[[str], str] = parity._fetch_secret,
    post: Callable = parity._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Compare the bounded composite-key snapshot without reading values."""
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
        "selected_columns": ["worker_id", "key"],
        "identity": "checkpoints composite primary key (worker_id, key)",
        "values_read": False,
        "d1_database_id": parity.D1_DATABASE_ID,
        "turso_database": parity.TURSO_DATABASE,
        **summarize_checkpoint_rows(d1_rows, turso_rows),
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
        print("usage: queue_checkpoint_identity.py", file=stderr)
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except (CheckpointIdentityError, parity.ParityError) as exc:
        print(str(exc), file=stderr)
        return 1
    print(json.dumps(report, indent=2, sort_keys=True), file=stdout)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
