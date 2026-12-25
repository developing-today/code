#!/usr/bin/env python3
"""Classify D1-only queue lanes by whether the event log references them.

Usage: queue_lane_event_coverage.py
Exact CLI contract: no flags or positionals; unexpected arguments are rejected
before secret lookup or network access. Reads only lane keys and distinct
event lane keys, and emits aggregate counts without identifiers.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path

PARITY_SCRIPT = Path(__file__).with_name("queue_lane_parity.py")
PARITY_SPEC = importlib.util.spec_from_file_location("queue_lane_parity", PARITY_SCRIPT)
if PARITY_SPEC is None or PARITY_SPEC.loader is None:
    raise RuntimeError("queue_lane_parity helper is unavailable")
parity = importlib.util.module_from_spec(PARITY_SPEC)
PARITY_SPEC.loader.exec_module(parity)

EVENT_LANE_QUERY = (
    "SELECT DISTINCT json_extract(detail, '$.lane_id') AS lane_id, kind FROM events "
    "WHERE json_valid(detail) AND json_type(detail, '$.lane_id') = 'text'"
)


class LaneEventCoverageError(RuntimeError):
    """A safe, value-free report failure."""


def classify_event_refs(
    d1_ids: set[str],
    turso_ids: set[str],
    event_refs: set[tuple[str, str]],
) -> dict[str, int]:
    """Partition D1-only lane keys by claimed, other, or absent event refs."""
    delta = d1_ids - turso_ids
    any_event = {lane_id for lane_id, _kind in event_refs}
    claimed = {lane_id for lane_id, kind in event_refs if kind == "claimed"}
    if not claimed <= any_event:
        raise LaneEventCoverageError("claimed event set is inconsistent")
    claimed_event = delta & claimed
    other_event_only = (delta & any_event) - claimed
    no_event = delta - any_event
    return {
        "d1_only": len(delta),
        "claimed_event_seen": len(claimed_event),
        "other_event_only": len(other_event_only),
        "no_lane_event_seen": len(no_event),
    }


def _event_refs(rows: list[dict[str, object]]) -> set[tuple[str, str]]:
    refs: set[tuple[str, str]] = set()
    for row in rows:
        lane_id = row.get("lane_id")
        kind = row.get("kind")
        if (
            not isinstance(lane_id, str)
            or not lane_id
            or not isinstance(kind, str)
            or not kind
        ):
            raise LaneEventCoverageError("D1 event query returned malformed fields")
        refs.add((lane_id, kind))
    return refs


def build_report(
    secret_get: Callable[[str], str] = parity.base._fetch_secret,
    read_d1: Callable = parity.base._read_d1,
    read_turso: Callable = parity.base._read_turso,
    post: Callable = parity.base._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read-only event-coverage evidence for D1-only lane identities."""
    d1_token = secret_get(parity.base.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.base.TURSO_TOKEN_SECRET)
    d1_ids = parity._d1_ids(read_d1(parity.LANE_QUERY, d1_token, post))
    turso_ids = parity._turso_ids(read_turso(parity.LANE_QUERY, turso_token, post))
    event_refs = _event_refs(read_d1(EVENT_LANE_QUERY, d1_token, post))
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "d1_database_id": parity.base.D1_DATABASE_ID,
        "turso_database": parity.base.TURSO_DATABASE,
        "table": "lanes",
        "evidence_limits": (
            "Missing event refs cannot distinguish pre-claim no-result registration from pruned "
            "or otherwise absent history; they do not prove individual row origin."
        ),
        "event_coverage": classify_event_refs(d1_ids, turso_ids, event_refs),
    }


def main(
    argv: list[str] | None = None,
    *,
    secret_get: Callable[[str], str] = parity.base._fetch_secret,
    read_d1: Callable = parity.base._read_d1,
    read_turso: Callable = parity.base._read_turso,
    post: Callable = parity.base._post_json,
    stdout=None,
    stderr=None,
) -> int:
    argv = sys.argv[1:] if argv is None else argv
    stdout = sys.stdout if stdout is None else stdout
    stderr = sys.stderr if stderr is None else stderr
    if argv:
        stderr.write("usage: queue_lane_event_coverage.py (no arguments)\n")
        return 2
    try:
        report = build_report(
            secret_get=secret_get,
            read_d1=read_d1,
            read_turso=read_turso,
            post=post,
        )
    except (
        LaneEventCoverageError,
        parity.LaneParityError,
        parity.base.ParityError,
    ) as exc:
        stderr.write(f"queue_lane_event_coverage: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
