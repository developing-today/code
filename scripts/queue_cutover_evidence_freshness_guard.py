#!/usr/bin/env python3
"""Queue cutover evidence-freshness guard (#30093).

Cutover certification rests on evidence, and evidence ages: the bundle
must be fresh, bound to the head it certifies, complete across both
legs (legacy and d1), and produced by a named producer. Stale or
partial evidence cannot certify the cutover.
"""
from __future__ import annotations

import sys

REQUIRED_LEGS = ("legacy", "d1")


def validate_evidence(bundle: dict, now_epoch: int, head_sha: str,
                      max_age_seconds: int = 86400) -> list[str]:
    errors: list[str] = []
    produced = bundle.get("produced_at_epoch")
    if produced is None:
        errors.append("evidence without produced_at_epoch")
    else:
        age = now_epoch - produced
        if age < 0:
            errors.append("evidence produced in the future")
        elif age > max_age_seconds:
            errors.append(
                f"evidence age {age}s over bound {max_age_seconds}s")
    if (bundle.get("head_sha") or "") != head_sha:
        errors.append("evidence head_sha does not match certified head")
    if not (bundle.get("producer") or "").strip():
        errors.append("evidence without named producer")
    legs = bundle.get("legs") or {}
    for leg in REQUIRED_LEGS:
        entry = legs.get(leg)
        if not entry:
            errors.append(f"evidence missing {leg} leg")
        elif entry.get("result") != "pass":
            errors.append(f"{leg} leg result {entry.get('result')!r}")
    if bundle.get("certified") and errors:
        errors.append("certified on stale or partial evidence")
    return errors


def main() -> int:
    bundle = {"produced_at_epoch": 1000, "head_sha": "a" * 40,
              "producer": "fleet queue cutover evidence",
              "legs": {"legacy": {"result": "pass"},
                       "d1": {"result": "pass"}},
              "certified": True}
    errs = validate_evidence(bundle, 2000, "a" * 40)
    print("queue_cutover_evidence_freshness_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
