#!/usr/bin/env python3
"""Read-only aggregate identity comparison for D1 and Turso queue lanes.

Usage: queue_lane_parity.py
Exact CLI contract: no flags or positionals; unexpected arguments are rejected
before secret lookup or network access. Uses the named Fleet queue credentials
in memory and issues one SELECT of lane_id per database. Output contains only
aggregate counts; it never emits lane identifiers, row payloads, or credentials.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path

BASE_SCRIPT = Path(__file__).with_name("queue_state_parity.py")
BASE_SPEC = importlib.util.spec_from_file_location("queue_state_parity", BASE_SCRIPT)
if BASE_SPEC is None or BASE_SPEC.loader is None:
    raise RuntimeError("queue_state_parity helper is unavailable")
base = importlib.util.module_from_spec(BASE_SPEC)
BASE_SPEC.loader.exec_module(base)

LANE_QUERY = "SELECT lane_id FROM lanes ORDER BY lane_id"


class LaneParityError(RuntimeError):
    """A safe, value-free report failure."""


def compare_lane_ids(d1_ids: set[str], turso_ids: set[str]) -> dict[str, int]:
    """Return set-overlap counts; the oracle is the exact set partition."""
    shared = d1_ids & turso_ids
    return {
        "d1_count": len(d1_ids),
        "turso_count": len(turso_ids),
        "overlap": len(shared),
        "d1_only": len(d1_ids - turso_ids),
        "turso_only": len(turso_ids - d1_ids),
    }


def _d1_ids(rows: list[dict[str, object]]) -> set[str]:
    ids: set[str] = set()
    for row in rows:
        lane_id = row.get("lane_id")
        if not isinstance(lane_id, str) or not lane_id or lane_id in ids:
            raise LaneParityError("D1 lane query returned a malformed or duplicate key")
        ids.add(lane_id)
    return ids


def _turso_ids(rows: list[list[object]]) -> set[str]:
    ids: set[str] = set()
    for row in rows:
        if len(row) != 1 or not isinstance(row[0], str) or not row[0] or row[0] in ids:
            raise LaneParityError(
                "Turso lane query returned a malformed or duplicate key"
            )
        ids.add(row[0])
    return ids


def build_report(
    secret_get: Callable[[str], str] = base._fetch_secret,
    read_d1: Callable = base._read_d1,
    read_turso: Callable = base._read_turso,
    post: Callable = base._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read lane key sets and emit aggregate-only parity evidence."""
    d1_token = secret_get(base.D1_TOKEN_SECRET)
    turso_token = secret_get(base.TURSO_TOKEN_SECRET)
    d1_ids = _d1_ids(read_d1(LANE_QUERY, d1_token, post))
    turso_ids = _turso_ids(read_turso(LANE_QUERY, turso_token, post))
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "d1_database_id": base.D1_DATABASE_ID,
        "turso_database": base.TURSO_DATABASE,
        "table": "lanes",
        "interpretation": (
            "Aggregate lane-key identities only; differences are evidence for review, "
            "not instructions to copy, delete, or cut over data."
        ),
        "lane_ids": compare_lane_ids(d1_ids, turso_ids),
    }


def main(
    argv: list[str] | None = None,
    *,
    secret_get: Callable[[str], str] = base._fetch_secret,
    read_d1: Callable = base._read_d1,
    read_turso: Callable = base._read_turso,
    post: Callable = base._post_json,
    stdout=None,
    stderr=None,
) -> int:
    argv = sys.argv[1:] if argv is None else argv
    stdout = sys.stdout if stdout is None else stdout
    stderr = sys.stderr if stderr is None else stderr
    if argv:
        stderr.write("usage: queue_lane_parity.py (no arguments)\n")
        return 2
    try:
        report = build_report(
            secret_get=secret_get,
            read_d1=read_d1,
            read_turso=read_turso,
            post=post,
        )
    except (LaneParityError, base.ParityError) as exc:
        stderr.write(f"queue_lane_parity: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
