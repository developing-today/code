#!/usr/bin/env python3
"""Classify D1-only lane keys against migration seeds and claim history.

Usage: queue_lane_origin.py
Exact CLI contract: no flags or positionals; unexpected arguments are rejected
before secret lookup or network access. Reads only lane keys and distinct
claimed-event lane keys, and emits aggregate counts without identifiers.
"""

from __future__ import annotations

import importlib.util
import json
import re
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

ROOT = Path(__file__).resolve().parents[2]
MIGRATION = ROOT / "pkgs/fleet/migrations/0020_lane_identity.sql"
CLAIM_EVENT_QUERY = (
    "SELECT DISTINCT json_extract(detail, '$.lane_id') AS lane_id FROM events "
    "WHERE kind = 'claimed' AND json_valid(detail) "
    "AND json_type(detail, '$.lane_id') = 'text'"
)
SEED_INSERT = re.compile(
    r"insert\s+into\s+agent\.lanes\s*\([^)]*\)\s*values(.*?);",
    re.IGNORECASE | re.DOTALL,
)
SEED_ROW = re.compile(r"^\s*\('([^']+)'\s*,", re.MULTILINE)


class LaneOriginError(RuntimeError):
    """A safe, value-free report failure."""


def migration_seed_ids(path: Path = MIGRATION) -> set[str]:
    """Read the lane IDs explicitly inserted by migration 0020."""
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        raise LaneOriginError("lane identity migration is unavailable") from None
    match = SEED_INSERT.search(text)
    seeds = set(SEED_ROW.findall(match.group(1))) if match else set()
    if not seeds:
        raise LaneOriginError("lane identity migration has no recognized seeds")
    return seeds


def classify_delta(
    d1_ids: set[str],
    turso_ids: set[str],
    migration_ids: set[str],
    claimed_ids: set[str],
) -> dict[str, int]:
    """Partition D1-only identities by seed evidence, then claim-event evidence."""
    delta = d1_ids - turso_ids
    migration_seed = delta & migration_ids
    claimed_event = (delta - migration_seed) & claimed_ids
    no_claim_event = delta - migration_seed - claimed_event
    return {
        "d1_only": len(delta),
        "migration_seed": len(migration_seed),
        "claimed_event_seen": len(claimed_event),
        "no_claim_event_seen": len(no_claim_event),
    }


def _d1_ids(rows: list[dict[str, object]], label: str) -> set[str]:
    ids: set[str] = set()
    for row in rows:
        lane_id = row.get("lane_id")
        if not isinstance(lane_id, str) or not lane_id or lane_id in ids:
            raise LaneOriginError(f"D1 {label} query returned malformed keys")
        ids.add(lane_id)
    return ids


def build_report(
    secret_get: Callable[[str], str] = parity.base._fetch_secret,
    read_d1: Callable = parity.base._read_d1,
    read_turso: Callable = parity.base._read_turso,
    post: Callable = parity.base._post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read-only origin evidence for the current D1-only lane-key set."""
    seeds = migration_seed_ids()
    d1_token = secret_get(parity.base.D1_TOKEN_SECRET)
    turso_token = secret_get(parity.base.TURSO_TOKEN_SECRET)
    d1_ids = parity._d1_ids(read_d1(parity.LANE_QUERY, d1_token, post))
    turso_ids = parity._turso_ids(read_turso(parity.LANE_QUERY, turso_token, post))
    claimed_ids = _d1_ids(read_d1(CLAIM_EVENT_QUERY, d1_token, post), "claim event")
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "d1_database_id": parity.base.D1_DATABASE_ID,
        "turso_database": parity.base.TURSO_DATABASE,
        "table": "lanes",
        "migration": "pkgs/fleet/migrations/0020_lane_identity.sql",
        "migration_seed_count": len(seeds),
        "evidence_limits": (
            "A claimed event proves use, not the row's creation path. "
            "No claim event does not prove a row is unused."
        ),
        "classification": classify_delta(d1_ids, turso_ids, seeds, claimed_ids),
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
        stderr.write("usage: queue_lane_origin.py (no arguments)\n")
        return 2
    try:
        report = build_report(
            secret_get=secret_get,
            read_d1=read_d1,
            read_turso=read_turso,
            post=post,
        )
    except (LaneOriginError, parity.LaneParityError, parity.base.ParityError) as exc:
        stderr.write(f"queue_lane_origin: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
