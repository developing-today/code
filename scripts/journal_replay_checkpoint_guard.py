#!/usr/bin/env python3
"""Journal replay / checkpoint-cadence calibration guard (#22842).

Bounded slice: phase-isolated replay samples spanning 10^6-10^7
entries, phases reconciling with the total, and cadence derived as
the largest measured checkpoint distance meeting the restore budget.
Extrapolation past measured lengths is refused. Live measurement
stays open.
"""

from __future__ import annotations

import sys

MIN_ENTRIES = 10**6
MAX_ENTRIES = 10**7
PHASES = ("read_ms", "decode_ms", "apply_ms", "verify_ms")
PHASE_TOLERANCE = 0.05


def validate_samples(samples: list[dict]) -> list[str]:
    findings: list[str] = []
    if not samples:
        return ["no replay samples supplied"]
    lengths = [s.get("journal_entries") for s in samples]
    if not all(
        isinstance(n, int) and not isinstance(n, bool) and n > 0 for n in lengths
    ):
        findings.append("journal_entries must be positive integers")
        lengths = [n for n in lengths if isinstance(n, int)]
    if lengths and min(lengths) > MIN_ENTRIES:
        findings.append(f"shortest sample {min(lengths)} above 10^6: range not covered")
    if lengths and max(lengths) < MAX_ENTRIES:
        findings.append(f"longest sample {max(lengths)} below 10^7: range not covered")
    for s in samples:
        n = s.get("journal_entries")
        phases = [s.get(p) for p in PHASES]
        if not all(
            isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0
            for v in phases
        ):
            findings.append(f"sample {n}: phase timings missing (not phase-isolated)")
            continue
        total = s.get("total_ms")
        if not isinstance(total, (int, float)) or total <= 0:
            findings.append(f"sample {n}: total_ms missing/non-positive")
            continue
        if abs(sum(phases) - total) > PHASE_TOLERANCE * total:
            findings.append(
                f"sample {n}: phases sum {sum(phases)} != total {total} "
                f"(>5% unaccounted)"
            )
        dist = s.get("checkpoint_distance")
        if not isinstance(dist, int) or isinstance(dist, bool) or dist <= 0:
            findings.append(
                f"sample {n}: checkpoint_distance must be a positive integer"
            )
        elif isinstance(n, int) and dist > n:
            findings.append(f"sample {n}: checkpoint distance exceeds journal length")
    return findings


def derive_cadence(
    samples: list[dict], restore_budget_ms: float, target_entries: int
) -> tuple[int | None, list[str]]:
    """Largest measured checkpoint distance whose restore meets budget."""
    findings = validate_samples(samples)
    if findings:
        return None, findings
    if target_entries > MAX_ENTRIES:
        return None, [
            f"target {target_entries} beyond measured 10^7: "
            "extrapolation refused, measure first"
        ]
    eligible = [s for s in samples if s["total_ms"] <= restore_budget_ms]
    if not eligible:
        return None, [
            f"no measured checkpoint distance meets {restore_budget_ms}ms "
            "restore budget"
        ]
    return max(s["checkpoint_distance"] for s in eligible), []


def _sample(entries: int, distance: int, total: float) -> dict:
    q = total / 4
    return {
        "journal_entries": entries,
        "checkpoint_distance": distance,
        "read_ms": q,
        "decode_ms": q,
        "apply_ms": q,
        "verify_ms": q,
        "total_ms": total,
    }


def _self_check() -> int:
    samples = [
        _sample(10**6, 10**5, 400),
        _sample(10**7, 10**6, 4000),
        _sample(10**7, 5 * 10**5, 2000),
    ]
    assert validate_samples(samples) == []
    cadence, findings = derive_cadence(samples, 2500, 10**7)
    assert cadence == 5 * 10**5 and findings == []
    assert derive_cadence(samples, 2500, 10**8)[0] is None
    print("journal_replay_checkpoint_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
