#!/usr/bin/env python3
"""Guard for PM projection staleness (#9201).

The mobile/board projection is a read model: it must declare its source
watermark, never present stale data as fresh, name lag beyond bound,
and refuse direction controls when the projection is behind the
authoritative store.
"""

from __future__ import annotations

MAX_LAG_SECONDS = 300


def check_projection(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("source_watermark") is None:
        findings.append("projection has no source watermark")
    lag = record.get("lag_seconds")
    if lag is None:
        findings.append("projection lag is unmeasured")
    elif lag > MAX_LAG_SECONDS and not record.get("stale_banner"):
        findings.append(f"projection lag {lag}s exceeds {MAX_LAG_SECONDS}s unnamed")
    if record.get("presented_as_fresh") and (lag or 0) > MAX_LAG_SECONDS:
        findings.append("stale projection presented as fresh")
    if record.get("direction_enabled") and (lag or 0) > MAX_LAG_SECONDS:
        findings.append("direction controls enabled on a stale projection")
    if record.get("writer") != "orchestrator":
        findings.append("projection writer is not the single orchestrator")
    if not record.get("rebuild_receipt"):
        findings.append("projection rebuild has no receipt")
    return findings


def _good() -> dict:
    return {
        "source_watermark": 42,
        "lag_seconds": 30,
        "stale_banner": False,
        "presented_as_fresh": True,
        "direction_enabled": True,
        "writer": "orchestrator",
        "rebuild_receipt": "rb-1",
    }


if __name__ == "__main__":
    assert check_projection(_good()) == []
    print("pm_projection_staleness_guard self-check OK")
