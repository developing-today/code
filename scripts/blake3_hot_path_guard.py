#!/usr/bin/env python3
"""BLAKE3 hot-path guard (code#27756).

Pure-JS hashing at ~8-10 MB/s blows the Worker 30s CPU cap on >=1 GiB
streams. Admission requires measured throughput that fits the CPU
budget with headroom, and verified chunk reads under latency bound.
Pure policy core.
"""

from __future__ import annotations
from dataclasses import dataclass

CPU_CAP_S = 30.0
HEADROOM = 0.5
RANGE_P95_MAX_MS = 100.0


@dataclass(frozen=True)
class Path:
    total_bytes: int
    throughput_mb_s: float | None
    range_p95_ms: float | None
    native: bool


def evaluate(p: Path) -> list[str]:
    f = []
    if p.throughput_mb_s is None or p.throughput_mb_s <= 0:
        f.append("throughput-unmeasured")
    else:
        secs = (p.total_bytes / 1e6) / p.throughput_mb_s
        if secs > CPU_CAP_S * HEADROOM:
            f.append("hash-cpu-exceeds-budget")
    if p.total_bytes >= 1024**3 and not p.native and (p.throughput_mb_s or 0) < 100:
        f.append("pure-js-hot-path-on-gib-stream")
    if p.range_p95_ms is None:
        f.append("range-latency-unmeasured")
    elif p.range_p95_ms > RANGE_P95_MAX_MS:
        f.append("range-p95-over-bound")
    return f


def _self_check() -> None:
    assert evaluate(Path(1024**3, 500.0, 50.0, True)) == []
    assert "hash-cpu-exceeds-budget" in evaluate(Path(1024**3, 9.0, 50.0, False))
    print("blake3_hot_path_guard self-check ok")


if __name__ == "__main__":
    _self_check()
