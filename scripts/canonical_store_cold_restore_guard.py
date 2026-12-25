#!/usr/bin/env python3
"""Guard for #6816: canonical-store cold-restore discipline.

Kaneo/Grist/Pad canonical stores must not remain laptop-only unnamed;
each has backups local+R2+Drive with daily-30d/monthly-12mo retention,
a tested cold restore within 4h (no warm standby claimed), a laptop-off
drill, and restore verification by row/object counts — a backup that
was never restored is not evidence.
"""

from __future__ import annotations

STORES = ("kaneo", "grist", "pad")
DESTINATIONS = ("local", "r2", "drive")


def check(record: dict) -> list[str]:
    findings: list[str] = []
    stores = record.get("stores") or {}
    for name in STORES:
        store = stores.get(name)
        if store is None:
            findings.append(f"canonical store {name} missing from record")
            continue
        if store.get("laptop_only") and not store.get("migration_named"):
            findings.append(f"{name} laptop-only with no named migration")
        for dest in DESTINATIONS:
            if dest not in (store.get("backup_destinations") or []):
                findings.append(f"{name} has no {dest} backup")
        if (store.get("daily_retention_days") or 0) < 30:
            findings.append(f"{name} daily retention under 30d")
        if (store.get("monthly_retention_months") or 0) < 12:
            findings.append(f"{name} monthly retention under 12mo")
        hours = store.get("cold_restore_hours")
        if hours is None:
            findings.append(f"{name} cold restore never tested")
        elif hours > 4:
            findings.append(f"{name} cold restore {hours}h exceeds 4h bound")
        if not store.get("laptop_off_drill"):
            findings.append(f"{name} has no laptop-off drill")
        if not store.get("restore_counts_verified"):
            findings.append(f"{name} restore not verified by counts")
    if record.get("warm_standby_claimed"):
        findings.append("warm standby claimed; posture is tested cold restore")
    return findings


def _store() -> dict:
    return {
        "backup_destinations": ["local", "r2", "drive"],
        "daily_retention_days": 30,
        "monthly_retention_months": 12,
        "cold_restore_hours": 2.5,
        "laptop_off_drill": True,
        "restore_counts_verified": True,
    }


def _self_check() -> None:
    ok = {"stores": {name: _store() for name in STORES}}
    assert check(ok) == [], check(ok)
    print("canonical_store_cold_restore_guard self-check ok")


if __name__ == "__main__":
    _self_check()
