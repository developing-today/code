#!/usr/bin/env python3
"""Guard for PM Cloudflare-migration fallback drills (#14107).

Migration is proven by drill: fallback order is Cloudflare Tunnel then
Tailscale DNS, the drill is recent, data parity is checked before
cutover, rollback is named, and laptop-off operation is demonstrated,
not asserted.
"""

from __future__ import annotations

MAX_DRILL_AGE_DAYS = 30
FALLBACK_ORDER = ["cloudflare-tunnel", "tailscale-dns"]


def check_migration(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("fallback_order") != FALLBACK_ORDER:
        findings.append("fallback order is not tunnel-then-tailscale")
    age = record.get("drill_age_days")
    if age is None or age > MAX_DRILL_AGE_DAYS:
        findings.append("fallback drill is stale or unrecorded")
    if not record.get("parity_checked"):
        findings.append("cutover without data-parity check")
    if not record.get("rollback_named"):
        findings.append("rollback path is unnamed")
    if not record.get("laptop_off_demonstrated"):
        findings.append("laptop-off operation asserted, not demonstrated")
    if record.get("cutover") and not record.get("drill_passed"):
        findings.append("cutover claimed without a passing drill")
    return findings


def _good() -> dict:
    return {
        "fallback_order": list(FALLBACK_ORDER),
        "drill_age_days": 5,
        "parity_checked": True,
        "rollback_named": True,
        "laptop_off_demonstrated": True,
        "cutover": True,
        "drill_passed": True,
    }


if __name__ == "__main__":
    assert check_migration(_good()) == []
    print("pm_migration_fallback_drill_guard self-check OK")
