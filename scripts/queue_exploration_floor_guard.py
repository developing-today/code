#!/usr/bin/env python3
"""Queue selection exploration-floor guard (#9204, lane OE slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Weighted sampling must keep an exploration floor, a starvation age bound, a
recorded deterministic seed, and a per-item weight cap.
Umbrella stays open for live wiring.
"""

import sys

MIN_EXPLORATION = 0.05
MAX_STARVATION_AGE_S = 604800
MAX_WEIGHT_RATIO = 100


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    share = record.get("exploration_share")
    if not isinstance(share, (int, float)) or isinstance(share, bool):
        f.append("exploration-share-missing")
    elif share < MIN_EXPLORATION:
        f.append("exploration-share-below-floor")
    elif share > 0.5:
        f.append("exploration-share-over-half")
    age = record.get("starvation_age_bound_s")
    if not isinstance(age, (int, float)) or isinstance(age, bool) or age <= 0:
        f.append("starvation-bound-missing")
    elif age > MAX_STARVATION_AGE_S:
        f.append("starvation-bound-over-max")
    if not record.get("seed_recorded"):
        f.append("seed-not-recorded")
    if record.get("seed_source") not in ("run-id", "ledger-offset", "recorded-random"):
        f.append("seed-source-unrecorded")
    ratio = record.get("max_weight_ratio")
    if not isinstance(ratio, (int, float)) or isinstance(ratio, bool) or ratio < 1:
        f.append("weight-cap-missing")
    elif ratio > MAX_WEIGHT_RATIO:
        f.append("weight-cap-over-bound")
    if record.get("starved_item_action") not in (
        "promote",
        "escalate",
        "promote-and-escalate",
    ):
        f.append("starved-item-no-action")
    return f


GOOD = {
    "exploration_share": 0.1,
    "starvation_age_bound_s": 86400,
    "seed_recorded": True,
    "seed_source": "run-id",
    "max_weight_ratio": 20,
    "starved_item_action": "promote-and-escalate",
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("queue_exploration_floor_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
