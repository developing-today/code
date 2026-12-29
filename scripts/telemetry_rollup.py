#!/usr/bin/env python3
"""Telemetry rollup core (#6759).

One stats pipeline under fleet init: many producers emit events, the
rollup is the single place they become comparable numbers. This pure
core buckets events into fixed windows per (source, metric) and
accounts for everything it does not count, because a rollup that
silently drops input manufactures confidence:

- Duplicate event ids are counted once (first wins); the duplicate
  count is reported, not hidden.
- Events missing a required field (event_id, source, metric, ts,
  value) are rejected with a per-field count, never coerced.
- Events older than the watermark are late: counted separately and
  excluded from windows, so a straggler cannot rewrite history.
- Output rows are deterministically sorted by
  (window_start, source, metric).
"""

from collections import Counter

REQUIRED_FIELDS = ("event_id", "source", "metric", "ts", "value")


def rollup(events, window_seconds=3600, watermark=None):
    """Return {"rows": [...], "accounting": {...}} for event dicts."""
    if window_seconds <= 0:
        raise ValueError("window_seconds must be positive")
    seen_ids = set()
    buckets = {}
    accounting = Counter()
    rejected_fields = Counter()
    for event in events:
        missing = [
            f for f in REQUIRED_FIELDS if event.get(f) is None or event.get(f) == ""
        ]
        if missing:
            accounting["rejected"] += 1
            rejected_fields.update(missing)
            continue
        if event["event_id"] in seen_ids:
            accounting["duplicates"] += 1
            continue
        seen_ids.add(event["event_id"])
        ts = event["ts"]
        if watermark is not None and ts < watermark:
            accounting["late"] += 1
            continue
        try:
            value = float(event["value"])
        except (TypeError, ValueError):
            accounting["rejected"] += 1
            rejected_fields.update(["value"])
            continue
        window_start = int(ts // window_seconds) * window_seconds
        key = (window_start, event["source"], event["metric"])
        bucket = buckets.setdefault(
            key, {"count": 0, "sum": 0.0, "min": value, "max": value}
        )
        bucket["count"] += 1
        bucket["sum"] += value
        bucket["min"] = min(bucket["min"], value)
        bucket["max"] = max(bucket["max"], value)
        accounting["counted"] += 1
    rows = []
    for (window_start, source, metric), bucket in sorted(buckets.items()):
        rows.append(
            {
                "window_start": window_start,
                "source": source,
                "metric": metric,
                "count": bucket["count"],
                "sum": bucket["sum"],
                "min": bucket["min"],
                "max": bucket["max"],
                "mean": bucket["sum"] / bucket["count"],
            }
        )
    return {
        "rows": rows,
        "accounting": {
            **dict(sorted(accounting.items())),
            "rejected_fields": dict(sorted(rejected_fields.items())),
        },
    }
