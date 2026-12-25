#!/usr/bin/env python3
"""Downtime-window demonstration scoring (#13262).

A demonstration replays the predictor as-of BEFORE a named historical
complete-downtime episode (no lookahead), then publishes predicted-vs-
realized start/end/overlap error. Incomplete records do not publish.
"""

from __future__ import annotations

from datetime import datetime
from statistics import median


def _t(value: str) -> datetime:
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def score_episode(episode: dict) -> dict:
    for key in (
        "name",
        "as_of",
        "realized_start",
        "realized_end",
        "predicted_start",
        "predicted_end",
    ):
        if not episode.get(key):
            raise ValueError(f"missing {key}: demonstration record is incomplete")
    as_of, rs, re_ = (
        _t(episode["as_of"]),
        _t(episode["realized_start"]),
        _t(episode["realized_end"]),
    )
    ps, pe = _t(episode["predicted_start"]), _t(episode["predicted_end"])
    if as_of >= rs:
        raise ValueError("lookahead: predictor must run as-of before the episode")
    if re_ <= rs or pe <= ps:
        raise ValueError("window end must be after start")
    overlap = max(0.0, (min(re_, pe) - max(rs, ps)).total_seconds() / 60)
    union = (max(re_, pe) - min(rs, ps)).total_seconds() / 60
    return {
        "name": episode["name"],
        "start_error_min": abs((ps - rs).total_seconds()) / 60,
        "end_error_min": abs((pe - re_).total_seconds()) / 60,
        "overlap_min": overlap,
        "iou": overlap / union if union else 0.0,
    }


def publish_record(episode: dict, ledger_link: str) -> dict:
    if not ledger_link:
        raise ValueError("error must be published in the accuracy ledger and linked")
    record = score_episode(episode)
    record["ledger_link"] = ledger_link
    record["complete_downtime"] = bool(episode.get("complete_downtime"))
    if not record["complete_downtime"]:
        raise ValueError("demonstration episode must be a complete-downtime wall")
    return record


def aggregate(records: list[dict]) -> dict:
    if not records:
        raise ValueError("no records to aggregate")
    return {
        "count": len(records),
        "median_start_error_min": median(r["start_error_min"] for r in records),
        "median_end_error_min": median(r["end_error_min"] for r in records),
        "median_iou": median(r["iou"] for r in records),
    }


def main() -> int:
    ep = {
        "name": "sunday-reopening",
        "complete_downtime": True,
        "as_of": "2026-12-20T00:00:00Z",
        "realized_start": "2026-12-20T06:00:00Z",
        "realized_end": "2026-12-20T22:00:00Z",
        "predicted_start": "2026-12-20T05:00:00Z",
        "predicted_end": "2026-12-20T22:00:00Z",
    }
    rec = publish_record(ep, "#9572")
    assert rec["start_error_min"] == 60 and rec["overlap_min"] == 960
    print("downtime_window_demo: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
