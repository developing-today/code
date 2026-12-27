#!/usr/bin/env python3
"""Measure a synthetic public-holder Bloom hint; no wire format or network."""
from __future__ import annotations

import argparse
import hashlib
import json
import math

EXACT_V1_PREFIX_BYTES = 256 * 32
MISSING_PROBES = 10_000
SEEDS = (7, 19, 41)
SET_SIZES = (1_000, 5_000, 10_000)
TARGET_PROBABILITY = 0.01


def public_fixture_hash(seed: int, family: str, index: int) -> bytes:
    return hashlib.sha256(f"id-holder-probe-v1:{seed}:{family}:{index}".encode("ascii")).digest()


def positions(blob_id: bytes, bits: int, probes: int):
    material = hashlib.sha256(b"id.synthetic.holder.hint.v1\0" + blob_id).digest()
    start = int.from_bytes(material[:8], "big")
    step = int.from_bytes(material[8:16], "big") | 1
    for i in range(probes):
        yield (start + i * step) % bits


def measure(seed: int, count: int, bitmap_bytes: int | None = None) -> dict[str, int]:
    byte_count = (
        math.ceil(-count * math.log(TARGET_PROBABILITY) / (math.log(2) ** 2 * 8))
        if bitmap_bytes is None else bitmap_bytes
    )
    bits = byte_count * 8
    probes = max(1, round((bits / count) * math.log(2)))
    bitmap = bytearray(byte_count)
    present = {public_fixture_hash(seed, "held", i) for i in range(count)}
    missing = {public_fixture_hash(seed, "absent", i) for i in range(MISSING_PROBES)}
    if len(present) != count or len(missing) != MISSING_PROBES or not present.isdisjoint(missing):
        raise RuntimeError("synthetic fixture IDs must be distinct")
    for blob_id in present:
        for bit in positions(blob_id, bits, probes):
            bitmap[bit // 8] |= 1 << (bit % 8)

    def hint(blob_id: bytes) -> bool:
        return all(bitmap[bit // 8] & (1 << (bit % 8)) for bit in positions(blob_id, bits, probes))

    misses = sum(not hint(blob_id) for blob_id in present)
    if misses:
        raise RuntimeError(f"{misses} false negatives for seed {seed} and size {count}")
    matched_absent = sum(hint(blob_id) for blob_id in missing)
    return {
        "seed": seed,
        "held": count,
        "hint_raw_bytes": len(bitmap),
        "hash_probes": probes,
        "absent_tested": len(missing),
        "false_positives": matched_absent,
        "false_negatives": misses,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--bitmap-bytes", choices=(4096, EXACT_V1_PREFIX_BYTES), type=int,
        help="measure one fixed raw bitmap instead of sizing for a target rate",
    )
    args = parser.parse_args()
    if args.bitmap_bytes is not None:
        print(json.dumps({
            "format": "id.holder-hint.synthetic-fixed-measurement.v1",
            "bitmap_raw_bytes": args.bitmap_bytes,
            "exact_v1_prefix_raw_bytes": EXACT_V1_PREFIX_BYTES,
            "rows": [
                measure(seed, count, args.bitmap_bytes) for count in SET_SIZES for seed in SEEDS
            ],
        }, indent=2))
        return
    print(json.dumps({
        "format": "id.holder-hint.synthetic-measurement.v1",
        "target_probability": TARGET_PROBABILITY,
        "exact_v1_prefix_raw_bytes": EXACT_V1_PREFIX_BYTES,
        "rows": [measure(seed, count) for count in SET_SIZES for seed in SEEDS],
    }, indent=2))


if __name__ == "__main__":
    main()
