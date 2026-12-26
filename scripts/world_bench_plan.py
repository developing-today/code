#!/usr/bin/env python3
"""IDEA-0625 (#22002): world_bench benchmark plan validation.

A reproducible benchmark plan must cover the named axes -- StrictV1
NaN/SIMD/CoW overhead (integer + FP guests, x86-64 vs ARM64), L1/L2
singleflight memoization at 1,000 concurrent users, L3 checkpoint
interval trade-offs on 100k-event journals, ID-PCAP-v1 capture/replay
throughput -- with pinned inputs so runs are comparable.
"""

from __future__ import annotations

REQUIRED_AXES = {
    "strictv1_nan": {"guests": {"integer", "fp"}, "arches": {"x86_64", "arm64"}},
    "memo_singleflight": {"concurrent_users": 1000, "levels": {"L1", "L2"}},
    "l3_checkpoint": {"journal_events": 100_000},
    "id_pcap_v1": {"directions": {"capture", "replay"}},
}


def validate_plan(plan: dict) -> list[str]:
    errors = []
    axes = plan.get("axes")
    if not isinstance(axes, dict):
        return ["plan.axes must be a table"]
    for axis, req in REQUIRED_AXES.items():
        got = axes.get(axis)
        if not isinstance(got, dict):
            errors.append(f"missing benchmark axis {axis!r}")
            continue
        for key, want in req.items():
            have = got.get(key)
            if isinstance(want, set):
                if not isinstance(have, (list, set)) or set(have) < want:
                    errors.append(
                        f"{axis}.{key} must cover {sorted(want)}, got {have!r}"
                    )
            elif have != want:
                errors.append(f"{axis}.{key} must be {want!r}, got {have!r}")
    # Reproducibility pins: without them numbers are not comparable.
    for pin in ("seed", "guest_build_hash", "host_kernel"):
        if not plan.get(pin):
            errors.append(f"plan must pin {pin!r} for reproducibility")
    reps = plan.get("repetitions")
    if not isinstance(reps, int) or isinstance(reps, bool) or reps < 3:
        errors.append("plan.repetitions must be an int >= 3")
    return errors


def default_plan() -> dict:
    return {
        "axes": {
            "strictv1_nan": {
                "guests": ["integer", "fp"],
                "arches": ["x86_64", "arm64"],
            },
            "memo_singleflight": {"concurrent_users": 1000, "levels": ["L1", "L2"]},
            "l3_checkpoint": {"journal_events": 100_000},
            "id_pcap_v1": {"directions": ["capture", "replay"]},
        },
        "seed": 1,
        "guest_build_hash": "pinned",
        "host_kernel": "pinned",
        "repetitions": 5,
    }


def _self_check() -> None:
    assert validate_plan(default_plan()) == []
    bad = default_plan()
    del bad["axes"]["id_pcap_v1"]
    assert validate_plan(bad)
    bad = default_plan()
    bad["axes"]["memo_singleflight"]["concurrent_users"] = 10
    assert validate_plan(bad)


if __name__ == "__main__":
    _self_check()
    print("world_bench_plan: ok")
