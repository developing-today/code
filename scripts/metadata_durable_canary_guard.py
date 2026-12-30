#!/usr/bin/env python3
"""Gate for enabling authenticated hosted metadata creation (#16096)."""

from __future__ import annotations

import json
from typing import Any, Iterable, Mapping


def _canonical(value: Any) -> str | None:
    try:
        return json.dumps(
            value, sort_keys=True, separators=(",", ":"), ensure_ascii=False
        )
    except (TypeError, ValueError):
        return None


def assess_canary(
    *,
    health: Mapping[str, Any],
    schema_tables: Iterable[str] = (),
    canary_authorized: bool = False,
    written_metadata: Any = None,
    d1_readback: Any = None,
    fresh_worker_readback: Any = None,
    db_failure_preserves_healing: bool | None = None,
    authenticated_create_enabled: bool = False,
) -> dict[str, Any]:
    """Require durable storage and exact canary readback before enablement."""
    findings: list[str] = []
    blockers: list[str] = []

    if health.get("d1_bound") is not True:
        blockers.append("d1_not_bound")
    if health.get("metadata_durable") is not True:
        blockers.append("metadata_not_durable")
    if health.get("rp_configured") is not True:
        blockers.append("restricted_rp_not_configured")

    tables = set(schema_tables)
    for table in ("fleet_metadata", "fleet_backfill_runs"):
        if table not in tables:
            blockers.append(f"missing_schema_table:{table}")

    if not canary_authorized:
        blockers.append("canary_not_authorized")

    written = _canonical(written_metadata) if written_metadata is not None else None
    if written_metadata is None:
        blockers.append("canary_write_missing")
    elif written is None:
        findings.append("written_metadata_not_json")
    for label, value in (("d1", d1_readback), ("fresh_worker", fresh_worker_readback)):
        if value is None:
            blockers.append(f"{label}_readback_missing")
        elif written is not None and _canonical(value) != written:
            findings.append(f"{label}_readback_mismatch")

    if db_failure_preserves_healing is None:
        blockers.append("db_failure_behavior_unverified")
    elif db_failure_preserves_healing is not True:
        findings.append("db_failure_breaks_healing_contract")

    ready = not findings and not blockers
    if authenticated_create_enabled and not ready:
        findings.append("authenticated_create_enabled_before_canary_gate")
        ready = False
    return {
        "status": "ready" if ready else ("blocked" if not findings else "failed"),
        "findings": sorted(set(findings)),
        "blockers": sorted(set(blockers)),
        "enable_authenticated_create": ready,
    }


def _self_check() -> None:
    metadata = {"id": "canary", "nested": {"b": 2, "a": 1}}
    result = assess_canary(
        health={"d1_bound": True, "metadata_durable": True, "rp_configured": True},
        schema_tables=["fleet_metadata", "fleet_backfill_runs"],
        canary_authorized=True,
        written_metadata=metadata,
        d1_readback={"nested": {"a": 1, "b": 2}, "id": "canary"},
        fresh_worker_readback=metadata,
        db_failure_preserves_healing=True,
    )
    assert result["status"] == "ready", result
    print("metadata_durable_canary_guard self-check ok")


if __name__ == "__main__":
    _self_check()
