#!/usr/bin/env python3
"""Recovery, ambiguous remote outcome, race and failure-injection tests guard core for #9449 (lane LZ, effort/m tranche 17).

Bounded slice only: validates a declared design/record shape. Live wiring,
adoption and deployment remain with the umbrella issue.
"""


def audit(d):
    f = []
    if not d.get("idempotency_key"):
        f.append("retried launch needs an idempotency key")
    if d.get("duplicate_launch_possible"):
        f.append("recovery must prove no duplicate launch")
    if not d.get("ambiguous_outcome_visible"):
        f.append("ambiguous remote outcome must be visible, not silently assumed")
    if d.get("ambiguous_assumed_success"):
        f.append("ambiguous outcome must not be assumed success")
    if d.get("ambiguous_assumed_failure_retry"):
        f.append("ambiguous outcome must not blind-retry (duplicate risk)")
    if not d.get("partial_effect_recoverable"):
        f.append("partial effect must be recoverable")
    if not d.get("crash_injection_tests"):
        f.append("crash/failure-injection tests required")
    if not d.get("race_tests"):
        f.append("race tests required (concurrent claim/launch)")
    if not d.get("single_writer"):
        f.append("recovery state needs a single writer")
    return f


def good():
    return {
        "idempotency_key": True,
        "ambiguous_outcome_visible": True,
        "partial_effect_recoverable": True,
        "crash_injection_tests": True,
        "race_tests": True,
        "single_writer": True,
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("pm_recovery_race_guard self-check OK")
