#!/usr/bin/env python3
"""Held-reserve burn guard (#8925).

Doctrine: a pool held as the fleet's final reserve should draw
nothing while the designated absorber still has headroom. On
2026-11-11 the held openai.alternate reserve burned +16pp of its
weekly window in about an hour, unattributed, and the steward ledger
recorded it as an observation line instead of filing an issue.

This guard is the pure core of the rule #8925 asked for: any
single-interval weekly move of at least ``threshold_pp`` percentage
points on a held reserve is a finding that must be filed in the same
pass, never an observation. Absorber pools are expected to move and
are ignored; a decrease is a window reset, not a burn. Readings are
validated fail-closed: a drifted percentage must never read as a
measurement.

CLI: ``reserve_burn_guard.py readings.json [--threshold-pp 5]`` where
the JSON object carries ``held_reserves`` (pool names), ``previous``
and ``current`` (lists of ``{"pool": ..., "weekly_used_pct": ...}``).
Findings print as JSON; exit 1 when any reserve burned, else 0.

Both windows are checked when present: the 2026-11-11 burn walled
the five-hour window (1% -> 100%) while weekly moved 81% -> 97%,
and a reserve already near its weekly ceiling can wall on the
five-hour window with a weekly move under the threshold. A
``five_hour_used_pct`` present in only one of the two readings is
drift and fails closed, exactly like a missing weekly reading.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from dataclasses import dataclass

DEFAULT_THRESHOLD_PP = 5.0


@dataclass(frozen=True)
class Finding:
    pool: str
    previous_used_pct: float
    current_used_pct: float
    delta_pp: float
    action: str = "file_issue_same_pass"
    window: str = "weekly"

    def as_dict(self) -> dict:
        return {
            "pool": self.pool,
            "window": self.window,
            "previous_used_pct": self.previous_used_pct,
            "current_used_pct": self.current_used_pct,
            "delta_pp": self.delta_pp,
            "action": self.action,
        }


def _pct(entry, field, label, pool, *, required):
    pct = entry.get(field)
    if pct is None and not required:
        return None
    if isinstance(pct, bool) or not isinstance(pct, (int, float)):
        raise ValueError(f"{label} reading for {pool!r} has no numeric {field}")
    pct = float(pct)
    if not math.isfinite(pct) or not 0.0 <= pct <= 100.0:
        raise ValueError(f"{label} {field} for {pool!r} out of range: {pct}")
    return pct


def _readings_by_pool(readings, label: str) -> dict[str, dict]:
    if not isinstance(readings, list):
        raise ValueError(f"{label} readings must be a list")
    by_pool: dict[str, dict] = {}
    for entry in readings:
        if not isinstance(entry, dict):
            raise ValueError(f"{label} reading must be an object: {entry!r}")
        pool = entry.get("pool")
        if not isinstance(pool, str) or not pool.strip():
            raise ValueError(f"{label} reading has no pool name: {entry!r}")
        # Normalize: " openai.alternate " is the same pool, and must
        # neither evade the duplicate check nor miss the held list.
        # Case is folded too: "OpenAI.Alternate" naming the held
        # reserve must not slip past the held list (#8925).
        pool = pool.strip().casefold()
        if pool in by_pool:
            raise ValueError(f"{label} readings name pool {pool!r} twice")
        by_pool[pool] = {
            "weekly": _pct(entry, "weekly_used_pct", label, pool, required=True),
            "five_hour": _pct(
                entry, "five_hour_used_pct", label, pool, required=False
            ),
        }
    return by_pool


def evaluate(
    previous, current, held_reserves, threshold_pp: float = DEFAULT_THRESHOLD_PP
) -> list[Finding]:
    """Flag held reserves whose weekly use rose >= threshold in one interval."""
    if isinstance(threshold_pp, bool) or not isinstance(threshold_pp, (int, float)):
        raise ValueError("threshold_pp must be numeric")
    threshold_pp = float(threshold_pp)
    if not math.isfinite(threshold_pp) or not 0 < threshold_pp <= 100:
        # A threshold above 100pp can never fire (percentages are
        # bounded to 0..100): that is a misconfiguration that would
        # silently disable the guard, so it fails closed.
        raise ValueError("threshold_pp must be in (0, 100]")
    if not isinstance(held_reserves, (list, tuple, set)):
        raise ValueError("held_reserves must be a list of pool names")
    held = []
    for pool in held_reserves:
        if not isinstance(pool, str) or not pool.strip():
            raise ValueError(f"held reserve name must be a non-empty string: {pool!r}")
        pool = pool.strip().casefold()
        if pool not in held:
            held.append(pool)
    before = _readings_by_pool(previous, "previous")
    after = _readings_by_pool(current, "current")
    findings = []
    for pool in held:
        if pool not in before or pool not in after:
            raise ValueError(
                f"held reserve {pool!r} missing from previous or current readings"
            )
        for window in ("weekly", "five_hour"):
            start, end = before[pool][window], after[pool][window]
            if (start is None) != (end is None):
                raise ValueError(
                    f"held reserve {pool!r} {window} reading present in "
                    "only one of previous/current"
                )
            if start is None:
                continue
            delta = end - start
            if delta >= threshold_pp:
                findings.append(
                    Finding(pool, start, end, round(delta, 6), window=window)
                )
    return findings


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("readings", help="JSON file: held_reserves, previous, current")
    parser.add_argument("--threshold-pp", type=float, default=DEFAULT_THRESHOLD_PP)
    args = parser.parse_args(argv)
    with open(args.readings, encoding="utf-8") as handle:
        payload = json.load(handle)
    if not isinstance(payload, dict):
        raise ValueError("readings file must contain a JSON object")
    findings = evaluate(
        payload.get("previous"),
        payload.get("current"),
        payload.get("held_reserves"),
        threshold_pp=args.threshold_pp,
    )
    print(json.dumps([f.as_dict() for f in findings], indent=2))
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
