#!/usr/bin/env python3
"""Measured pool-expiry ordering classification (#18656)."""

from __future__ import annotations

from datetime import datetime, timezone
from typing import Any, Iterable, Mapping


def _parse_time(value: Any) -> datetime | None:
    if not isinstance(value, str) or not value.strip():
        return None
    text = value.strip().replace("Z", "+00:00")
    try:
        parsed = datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        return None
    return parsed.astimezone(timezone.utc)


def assess_order(
    *,
    chains: Iterable[Mapping[str, Any]],
    resets: Mapping[str, Any],
    reserve_plans: Iterable[str] = (),
    prerequisites: Mapping[str, bool] | None = None,
    measured_at: Any = None,
    now: Any = None,
    max_age_hours: float = 24.0,
) -> dict[str, Any]:
    """Separate actionable inversions, reserve notes, unknowns, and gates.

    A protected reserve intentionally remains last even when its measured
    reset is earlier; that is a policy note, never a route-order finding.
    Unresolved prerequisites block edits without hiding the measurement.
    """
    findings: list[str] = []
    notes: list[str] = []
    unknowns: list[str] = []
    reserve = set(reserve_plans)
    prereqs = dict(prerequisites or {})

    measured = _parse_time(measured_at) if measured_at is not None else None
    current = _parse_time(now) if now is not None else None
    if measured_at is not None and measured is None:
        unknowns.append("invalid_measured_at")
    if now is not None and current is None:
        unknowns.append("invalid_now")
    if measured is not None and current is not None:
        age_hours = (current - measured).total_seconds() / 3600
        if age_hours < 0:
            unknowns.append("measurement_from_future")
        elif age_hours > max_age_hours:
            unknowns.append("stale_measurement")

    parsed_resets: dict[str, datetime] = {}
    for plan, value in resets.items():
        parsed = _parse_time(value)
        if parsed is None:
            unknowns.append(f"invalid_or_missing_reset:{plan}")
        else:
            parsed_resets[plan] = parsed

    for chain in chains:
        name = str(chain.get("name") or "unnamed")
        order = list(chain.get("order") or [])
        if len(order) != len(set(order)):
            findings.append(f"duplicate_plan:{name}")
        for plan in order:
            if plan not in resets:
                unknowns.append(f"missing_reset:{name}:{plan}")
        for earlier, later in zip(order, order[1:]):
            if earlier not in parsed_resets or later not in parsed_resets:
                continue
            if parsed_resets[later] < parsed_resets[earlier]:
                label = f"{name}:{later}_expires_before_{earlier}"
                if earlier in reserve or later in reserve:
                    notes.append(f"reserve_policy_override:{label}")
                else:
                    findings.append(f"expiry_inversion:{label}")

    unresolved = sorted(name for name, done in prereqs.items() if not done)
    if findings and unresolved:
        status = "blocked_by_prerequisite"
    elif findings:
        status = "actionable"
    elif unknowns:
        status = "unknown"
    else:
        status = "ready"
    return {
        "status": status,
        "findings": sorted(set(findings)),
        "notes": sorted(set(notes)),
        "unknowns": sorted(set(unknowns)),
        "unresolved_prerequisites": unresolved,
        "edit_authorized": status == "actionable",
    }


def _self_check() -> None:
    result = assess_order(
        chains=[{"name": "summit", "order": ["opus-plan", "sol-plan"]}],
        resets={
            "opus-plan": "2026-12-08T00:00:00Z",
            "sol-plan": "2026-12-03T00:00:00Z",
        },
        reserve_plans=["sol-plan"],
    )
    assert result["status"] == "ready" and result["notes"], result
    print("pool_expiry_order_guard self-check ok")


if __name__ == "__main__":
    _self_check()
