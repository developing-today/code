#!/usr/bin/env python3
"""Worker hash CPU-budget core (#27756 slice).

Pure-JS BLAKE3 measured ~8-10 MB/s and 4 MiB verified chunk reads
>100 ms, blowing the 30 s Worker CPU cap on >=1 GiB streams. This
core estimates CPU/latency from measured throughput, bounds range
verification to sub-chunk leaves, and refuses strategies that cannot
fit the cap. Wasm/native wiring stays on #27756.
"""

from __future__ import annotations
import math
from dataclasses import dataclass

WORKER_CPU_CAP_S = 30.0
MIB = 1024**2
MAX_LEAF_BYTES = 64 * 1024
MIN_LEAF_BYTES = 8 * 1024


@dataclass(frozen=True)
class Assessment:
    ok: bool
    cpu_seconds: float
    reasons: tuple[str, ...] = ()


def cpu_seconds(total_bytes: int, mib_per_second: float) -> float:
    if total_bytes <= 0 or mib_per_second <= 0:
        raise ValueError("bytes and throughput must be positive")
    return (total_bytes / MIB) / mib_per_second


def assess_stream(
    total_bytes: int,
    mib_per_second: float,
    *,
    cap_s: float = WORKER_CPU_CAP_S,
    direct_to_r2: bool = False,
) -> Assessment:
    """Direct-to-R2 multipart consumes zero Worker CPU for the transfer."""
    if direct_to_r2:
        return Assessment(ok=True, cpu_seconds=0.0)
    secs = cpu_seconds(total_bytes, mib_per_second)
    if secs > cap_s:
        return Assessment(
            False,
            secs,
            (
                f"{secs:.1f}s exceeds Worker CPU cap {cap_s:.0f}s; use "
                "Wasm-SIMD/native digest or direct-to-R2 upload",
            ),
        )
    return Assessment(True, secs)


def range_verify_bytes(range_len: int, leaf_bytes: int) -> int:
    """Bytes that must be hashed to verify a range: whole leaves only,
    never the full 4 MiB chunk. Leaf size is bounded 8-64 KiB."""
    if range_len <= 0:
        raise ValueError("range_len must be positive")
    if not (MIN_LEAF_BYTES <= leaf_bytes <= MAX_LEAF_BYTES):
        raise ValueError("leaf size outside 8-64 KiB bound")
    return math.ceil(range_len / leaf_bytes) * leaf_bytes


def range_latency_ms(range_len: int, leaf_bytes: int, mib_per_second: float) -> float:
    return (
        cpu_seconds(range_verify_bytes(range_len, leaf_bytes), mib_per_second) * 1000.0
    )


def choose_leaf(total_bytes: int, max_leaves: int = 1 << 20) -> int:
    """Smallest bounded leaf keeping the leaf table itself bounded."""
    if total_bytes <= 0 or max_leaves <= 0:
        raise ValueError("inputs must be positive")
    leaf = MIN_LEAF_BYTES
    while leaf < MAX_LEAF_BYTES and math.ceil(total_bytes / leaf) > max_leaves:
        leaf *= 2
    if math.ceil(total_bytes / leaf) > max_leaves:
        raise ValueError("stream too large for bounded leaf table")
    return leaf


if __name__ == "__main__":
    a = assess_stream(1024 * MIB, 9.86)
    assert not a.ok and a.cpu_seconds > 100
    assert assess_stream(1024 * MIB, 9.86, direct_to_r2=True).ok
    assert range_verify_bytes(40, 64 * 1024) == 64 * 1024
    print("worker_hash_budget self-check ok")
