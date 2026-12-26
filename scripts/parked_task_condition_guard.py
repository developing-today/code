#!/usr/bin/env python3
"""Guard core for #16006: parked-task condition revalidation sanity.

Names: a parked task whose condition kind is unknown/unevaluable, a
revalidation interval outside sane bounds, a condition that has been met
past the grace window while the task stays parked, and a flapping condition
(met/unmet oscillation) with no hysteresis.
"""

from __future__ import annotations

KNOWN_CONDITIONS = {
    "time-after",
    "issue-closed",
    "pr-merged",
    "quota-reset",
    "host-reachable",
    "secret-present",
}
MIN_INTERVAL_S = 60
MAX_INTERVAL_S = 86400
GRACE_S = 3600
FLAP_THRESHOLD = 4


def evaluate(tasks: list[dict]) -> list[str]:
    findings: list[str] = []
    for t in tasks:
        tid = t.get("id", "<missing>")
        kind = t.get("condition_kind")
        if kind not in KNOWN_CONDITIONS:
            findings.append(f"parked task {tid} condition kind {kind!r} not evaluable")
        interval = t.get("revalidate_interval_s")
        if interval is None or not (MIN_INTERVAL_S <= interval <= MAX_INTERVAL_S):
            findings.append(
                f"parked task {tid} revalidate interval {interval!r} out of bounds"
            )
        if (
            t.get("condition_met")
            and t.get("met_for_s", 0) > GRACE_S
            and t.get("still_parked", True)
        ):
            findings.append(
                f"parked task {tid} condition met {t['met_for_s']}s ago but still parked"
            )
        if t.get("flap_count", 0) >= FLAP_THRESHOLD and not t.get("hysteresis"):
            findings.append(
                f"parked task {tid} condition flapping ({t['flap_count']} flips) without hysteresis"
            )
    return findings


def self_check() -> None:
    ok = [{"id": "t1", "condition_kind": "issue-closed", "revalidate_interval_s": 900}]
    assert evaluate(ok) == []
    assert evaluate(
        [{"id": "t2", "condition_kind": "vibes", "revalidate_interval_s": 900}]
    )
    print("parked_task_condition_guard self-check OK")


if __name__ == "__main__":
    self_check()
