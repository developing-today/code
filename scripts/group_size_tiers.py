#!/usr/bin/env python3
"""Group size warning tiers for status surfaces (IDEA-0306, #22363).

Group status (CLI and web) shows the same tier classification:
thresholds at 96, 128 and 1,000 members, plus a re-add churn warning
when joins+leaves in the observation window are large relative to the
group.  Pure evaluation so both surfaces render identical verdicts
from the same inputs.  Refs #18437, #2056.
"""

from __future__ import annotations

import sys

# (lower bound inclusive, tier name, warning level)
TIERS = [
    (1000, "very-large", "critical"),
    (128, "large", "warning"),
    (96, "growing", "notice"),
    (0, "standard", "none"),
]
CHURN_RATIO_WARN = 0.25  # (joins+leaves)/size in window
CHURN_MIN_EVENTS = 8  # ignore tiny groups' noise


def classify_size(size):
    """Return (tier, level, next_threshold or None) for a group size."""
    if not isinstance(size, int) or isinstance(size, bool) or size < 0:
        raise ValueError("size must be a non-negative int")
    for bound, tier, level in TIERS:
        if size >= bound:
            nxt = min((b for b, _, _ in TIERS if b > size), default=None)
            return tier, level, nxt
    raise AssertionError("unreachable")


def churn_warning(size, joins, leaves):
    """Re-add churn warning dict, or None when churn is unremarkable."""
    for name, value in (("joins", joins), ("leaves", leaves)):
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            raise ValueError(f"{name} must be a non-negative int")
    events = joins + leaves
    if events < CHURN_MIN_EVENTS or size == 0:
        return None
    ratio = events / size
    if ratio < CHURN_RATIO_WARN:
        return None
    return {
        "code": "re-add-churn",
        "events": events,
        "ratio": round(ratio, 4),
        "detail": "membership churn is high relative to group size; "
        "re-add costs dominate group encryption work",
    }


def status_surface(size, joins=0, leaves=0, surface="cli"):
    """One verdict dict rendered identically by CLI and web surfaces."""
    if surface not in ("cli", "web"):
        raise ValueError("surface must be 'cli' or 'web'")
    tier, level, nxt = classify_size(size)
    warnings = []
    if level != "none":
        warnings.append(
            {
                "code": f"size-{tier}",
                "level": level,
                "detail": f"group size {size} is in the {tier} tier",
            }
        )
    churn = churn_warning(size, joins, leaves)
    if churn:
        warnings.append(churn)
    return {
        "surface": surface,
        "size": size,
        "tier": tier,
        "level": level,
        "next_threshold": nxt,
        "warnings": warnings,
    }


def tier_crossing(previous_size, current_size):
    """Tier names crossed between two sizes (for one-shot notices)."""
    lo, hi = sorted((previous_size, current_size))
    return [
        tier for bound, tier, _ in reversed(TIERS) if lo < bound <= hi and bound > 0
    ]


def main(argv=None):
    for size in (42, 96, 128, 1000):
        verdict = status_surface(size, joins=size // 2, leaves=size // 4)
        print(
            f"size={size} tier={verdict['tier']} "
            f"warnings={[w['code'] for w in verdict['warnings']]}"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
