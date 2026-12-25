#!/usr/bin/env python3
"""Fleet queue cutover rollback readiness guard (#30093).

Cutover evidence is not readiness if there is no way back: a named
rollback trigger and owner, the legacy path retained through a soak,
a fresh rehearsal, and no legacy deletion before green evidence plus
soak. Deleting the fallback early makes a bad cutover permanent.
"""

from __future__ import annotations

import sys


def validate_rollback(
    plan: dict, min_soak_days: int = 7, max_rehearsal_age_days: int = 30
) -> list[str]:
    errors: list[str] = []
    if not (plan.get("rollback_trigger") or "").strip():
        errors.append("no rollback trigger named")
    if not (plan.get("rollback_owner") or "").strip():
        errors.append("no rollback owner named")
    soak = plan.get("soak_days")
    if not isinstance(soak, (int, float)) or soak < 0:
        errors.append("soak_days must be a non-negative number")
        soak = 0
    deleted = bool(plan.get("legacy_deleted"))
    retained = bool(plan.get("legacy_retained"))
    if deleted and retained:
        errors.append("legacy both retained and deleted")
    if not deleted and not retained:
        errors.append(
            "legacy path neither retained nor deleted: rollback target unaccounted"
        )
    if deleted and soak < min_soak_days:
        errors.append(
            f"legacy deleted after {soak}d soak, under {min_soak_days}d floor"
        )
    if deleted and not plan.get("evidence_green"):
        errors.append("legacy deleted without green cutover evidence")
    if plan.get("cutover_complete"):
        if not plan.get("rollback_rehearsed"):
            errors.append("cutover complete without rollback rehearsal")
        age = plan.get("rehearsal_age_days")
        if not isinstance(age, (int, float)) or age < 0:
            errors.append("rehearsal age unknown")
        elif age > max_rehearsal_age_days:
            errors.append(
                f"rollback rehearsal {age}d old, over "
                f"{max_rehearsal_age_days}d freshness bound"
            )
        if soak < min_soak_days and deleted:
            pass  # already named above; do not double-report
    if plan.get("dual_write_claimed") and not plan.get("dual_write_proven"):
        errors.append("dual-write claimed but not proven")
    return errors


def main() -> int:
    plan = {
        "rollback_trigger": "cutover evidence red for 2 runs",
        "rollback_owner": "felix",
        "soak_days": 3,
        "legacy_retained": True,
        "legacy_deleted": False,
        "evidence_green": False,
        "cutover_complete": False,
        "rollback_rehearsed": True,
        "rehearsal_age_days": 2,
    }
    errs = validate_rollback(plan)
    print("queue_cutover_rollback_readiness_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
