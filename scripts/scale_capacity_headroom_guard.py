#!/usr/bin/env python3
"""Guard for #6281 (scale & performance): capacity headroom slice.

Distinct from lane JO's scale_degradation_policy (shed order): this checks
that saturation is seen coming — measured usage only, headroom warning
before the limit, and a growth projection with a plan when full is near.
"""

import sys

WARN_HEADROOM = 0.20
PLAN_DAYS = 30


def validate(record):
    findings = []
    resources = record.get("resources") or []
    if not resources:
        findings.append("no resources inventoried")
    for res in resources:
        name = res.get("name") or "<unnamed>"
        capacity = res.get("capacity")
        used = res.get("used")
        if not res.get("measured"):
            findings.append(f"resource {name} usage is not measured")
            continue
        if not capacity or capacity <= 0:
            findings.append(f"resource {name} capacity unknown or non-positive")
            continue
        if used is None or used < 0:
            findings.append(f"resource {name} used amount unknown")
            continue
        if used > capacity:
            findings.append(f"resource {name} used {used} exceeds capacity {capacity}")
            continue
        headroom = (capacity - used) / capacity
        if headroom < WARN_HEADROOM and not res.get("warning_raised"):
            findings.append(
                f"resource {name} headroom {headroom:.0%} below "
                f"{WARN_HEADROOM:.0%} with no warning"
            )
        growth = res.get("growth_per_day") or 0
        if growth > 0:
            days = (capacity - used) / growth
            if days < PLAN_DAYS and not res.get("capacity_plan"):
                findings.append(
                    f"resource {name} full in {days:.0f} days with no capacity plan"
                )
    return findings


def _self_check():
    good = {
        "resources": [
            {
                "name": "journal",
                "used": 40,
                "capacity": 100,
                "measured": True,
                "growth_per_day": 1,
                "warning_raised": False,
                "capacity_plan": "compact weekly",
            },
        ]
    }
    assert validate(good) == [], validate(good)
    assert validate(
        {
            "resources": [
                {"name": "journal", "used": 95, "capacity": 100, "measured": True}
            ]
        }
    )
    print("scale_capacity_headroom_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
