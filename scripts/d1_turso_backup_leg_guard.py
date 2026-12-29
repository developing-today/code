#!/usr/bin/env python3
"""D1 -> Turso backup-leg policy core (#13458).

Weekly D1 exports land in a dedicated Turso home
(`d1-backup-<name>`), replacing the prior import wholesale.
The home is a backup target, never a live read path; a failed
import leaves the previous import intact.  Secrets are named,
never valued, and any schedule created lands its
doc/fleet-schedule-registry.md row in the same PR.
"""

from __future__ import annotations

CADENCE_DAYS = 7


def home_name(d1_name: str) -> str:
    if not d1_name.strip() or "/" in d1_name:
        raise ValueError("plain D1 database name required")
    return f"d1-backup-{d1_name}"


def audit(leg: dict) -> list:
    findings = []
    if leg.get("cadence_days") != CADENCE_DAYS:
        findings.append("cadence is weekly")
    if leg.get("home") != home_name(leg.get("d1", "")):
        findings.append("home must be d1-backup-<name>")
    if leg.get("replace") != "wholesale":
        findings.append("import replaces the prior import wholesale")
    if not leg.get("failed_import_keeps_previous", False):
        findings.append("failed import must leave previous import intact")
    if leg.get("live_read_path"):
        findings.append("backup home is never a live read path")
    if leg.get("secret_values"):
        findings.append("secrets by name only")
    if not leg.get("schedule_registry_row"):
        findings.append("schedule registry row lands in the same PR")
    return findings


def due(*, last_export_day: int, today: int) -> bool:
    return today - last_export_day >= CADENCE_DAYS


def _self_check() -> None:
    good = {
        "d1": "fleet-queue-backup",
        "home": "d1-backup-fleet-queue-backup",
        "cadence_days": 7,
        "replace": "wholesale",
        "failed_import_keeps_previous": True,
        "live_read_path": False,
        "secret_values": False,
        "schedule_registry_row": True,
    }
    assert audit(good) == []
    assert audit(dict(good, live_read_path=True))
    assert due(last_export_day=0, today=7) and not due(last_export_day=0, today=6)
    print("d1_turso_backup_leg_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
