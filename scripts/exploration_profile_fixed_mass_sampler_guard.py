#!/usr/bin/env python3
"""Guard for #9493: exploration profile fixed-mass sampler (lane PO bounded slice).

Validates a declarative record; umbrella stays open for live wiring.
"""

import json, sys

RULES = [
    ("profile_versioned", "exploration profile is versioned and recorded per draw"),
    ("feature_disabled_default", "sampler ships feature-disabled by default"),
    ("fixed_mass_total", "exploration mass is fixed and sums to the declared total"),
    ("sampler_stable_seeded", "sampler is stable under a recorded seed"),
    ("candidate_set_recorded", "candidate set at draw time is recorded"),
    ("no_starvation_floor", "every eligible candidate keeps a non-zero floor"),
    ("profile_change_audited", "profile changes are audited with before/after"),
    ("draw_receipt_recorded", "each draw records profile version, seed and outcome"),
]


def validate(record):
    errors = []
    if not isinstance(record, dict):
        return ["record must be an object"]
    for key, desc in RULES:
        if record.get(key) is not True:
            errors.append(f"{key}: {desc}")
    return errors


def self_check():
    good = {k: True for k, _ in RULES}
    assert validate(good) == []
    for k, _ in RULES:
        bad = dict(good)
        bad[k] = False
        assert any(e.startswith(k) for e in validate(bad)), k
    return True


if __name__ == "__main__":
    if "--check" not in sys.argv:
        self_check()
        print("SELF-CHECK-PASS exploration_profile_fixed_mass_sampler_guard")
        sys.exit(0)
    rec = json.load(sys.stdin)
    errs = validate(rec)
    print(json.dumps({"ok": not errs, "errors": errs}))
    sys.exit(0 if not errs else 1)
