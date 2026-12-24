#!/usr/bin/env python3
"""Kangaroo flash-cache admission/write-amplification model (#27146).

Kangaroo (SOSP '21) caches tiny objects in three tiers: DRAM, a
small log-structured KLog (~5% of flash, with a partitioned DRAM
index), and the set-associative KSet (per-set Bloom filters in
DRAM).  Objects evicted from DRAM land in KLog first.  When a
KLog segment is flushed, an object is promoted into KSet only if
it was hit at least ``threshold`` times while resident in KLog
(collision-threshold amortized flush); one-hit wonders are
dropped instead of paying a second flash write.  That threshold
is the whole write-amplification trade: threshold 1 promotes
everything (no filtering), a high threshold filters harder but
also drops objects that would have been re-read from KSet.

This module makes the trade computable for a design checklist:
capacity split, admission decision, expected flash bytes written
per admitted object, and Bloom-filter false-positive sizing.
"""

import math

DEFAULT_KLOG_FRACTION = 0.05


def capacity_split(flash_bytes, klog_fraction=DEFAULT_KLOG_FRACTION):
    """Return {'klog_bytes':…, 'kset_bytes':…} for a flash size."""
    if flash_bytes <= 0:
        raise ValueError("flash_bytes must be positive")
    if not 0 < klog_fraction < 1:
        raise ValueError("klog_fraction must be between 0 and 1")
    klog = int(flash_bytes * klog_fraction)
    return {"klog_bytes": klog, "kset_bytes": flash_bytes - klog}


def admission_decision(hits_in_klog, threshold):
    """'promote' to KSet on KLog flush, or 'drop'."""
    if threshold < 1:
        raise ValueError("threshold must be at least 1")
    if hits_in_klog < 0:
        raise ValueError("hits_in_klog must not be negative")
    return "promote" if hits_in_klog >= threshold else "drop"


def write_amplification(*, object_bytes, threshold, hit_histogram):
    """Expected flash bytes written per DRAM-evicted object.

    ``hit_histogram`` maps KLog hit count -> fraction of objects
    with that many hits (fractions must sum to 1).  Every object
    pays one KLog write; promoted objects pay a second KSet
    write.  Returns a dict with the promoted fraction, bytes
    written per object, and amplification vs. one write.
    """
    if object_bytes <= 0:
        raise ValueError("object_bytes must be positive")
    total = sum(hit_histogram.values())
    if not math.isclose(total, 1.0, rel_tol=1e-9):
        raise ValueError(f"hit_histogram fractions sum to {total}, not 1")
    promoted = sum(
        fraction for hits, fraction in hit_histogram.items()
        if admission_decision(hits, threshold) == "promote"
    )
    bytes_written = object_bytes * (1 + promoted)
    return {
        "promoted_fraction": promoted,
        "bytes_written_per_object": bytes_written,
        "amplification": bytes_written / object_bytes,
    }


def bloom_false_positive_rate(bits_per_entry, hash_count=None):
    """Bloom FP rate; optimal hash count when not given."""
    if bits_per_entry <= 0:
        raise ValueError("bits_per_entry must be positive")
    if hash_count is None:
        hash_count = max(1, round(bits_per_entry * math.log(2)))
    if hash_count < 1:
        raise ValueError("hash_count must be at least 1")
    return (1 - math.exp(-hash_count / bits_per_entry)) ** hash_count


def validate_design(config):
    """Return (errors, warnings) for a Kangaroo design checklist.

    Config keys: flash_bytes, klog_fraction, threshold,
    object_bytes, hit_histogram, write_budget (max amplification),
    bloom_bits_per_entry.
    """
    errors, warnings = [], []
    config = dict(config or {})
    fraction = config.get("klog_fraction", DEFAULT_KLOG_FRACTION)
    threshold = config.get("threshold", 2)
    if not 0 < fraction < 1:
        errors.append("klog_fraction must be between 0 and 1")
    elif fraction > 0.20:
        warnings.append(
            f"klog_fraction {fraction} steals KSet capacity; Kangaroo "
            "uses ~5% of flash for KLog"
        )
    if threshold < 1:
        errors.append("threshold must be at least 1")
    elif threshold == 1:
        warnings.append(
            "threshold 1 promotes every object: no one-hit-wonder "
            "filtering, write amplification is maximal"
        )
    if config.get("object_bytes", 1) <= 0:
        errors.append("object_bytes must be positive")
    histogram = config.get("hit_histogram")
    budget = config.get("write_budget")
    if histogram and budget is not None and threshold >= 1:
        try:
            result = write_amplification(
                object_bytes=config.get("object_bytes", 1),
                threshold=threshold, hit_histogram=histogram,
            )
        except ValueError as exc:
            errors.append(str(exc))
        else:
            if result["amplification"] > budget:
                errors.append(
                    f"write amplification {result['amplification']:.3f} "
                    f"exceeds budget {budget} at threshold {threshold}"
                )
    bits = config.get("bloom_bits_per_entry")
    if bits is not None:
        rate = bloom_false_positive_rate(bits)
        if rate > 0.01:
            warnings.append(
                f"per-set Bloom false-positive rate {rate:.3%} at "
                f"{bits} bits/entry causes wasted KSet flash reads"
            )
    return errors, warnings
