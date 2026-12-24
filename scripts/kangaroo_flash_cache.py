#!/usr/bin/env python3
"""Kangaroo-style flash-cache admission / write-amplification model (#27146).

Models the hierarchical DRAM -> KLog -> KSet design from Kangaroo
(SOSP 2021, "Kangaroo: Caching Billions of Tiny Objects on Flash"):
KLog is a small (~5% of flash) log-structured first tier with a
partitioned in-DRAM index; KSets hold the bulk of flash, each guarded
by a per-set Bloom filter, and a KSet is flushed (rewritten) only once
enough KLog entries have collided into it -- the collision threshold --
so flush cost is amortized over many tiny objects.

Every rule is a pure function returning violations/decisions so a
design checklist can be checked mechanically for a concrete config.
"""
from dataclasses import dataclass

# KLog sizing: the paper uses ~5% of flash; accept a band around it so
# the checklist catches order-of-magnitude mistakes, not tuning.
KLOG_FRACTION_TARGET = 0.05
KLOG_FRACTION_MIN = 0.01
KLOG_FRACTION_MAX = 0.15


@dataclass(frozen=True)
class Layout:
    flash_bytes: int
    klog_bytes: int
    klog_partitioned_index: bool
    kset_bloom_filters: bool
    collision_threshold: int  # KLog entries per KSet before a flush
    write_amp_budget: float   # max flash bytes written per logical byte


def check_layout(layout: Layout) -> list[str]:
    """Return design-checklist violations for a proposed layout."""
    violations = []
    if layout.flash_bytes <= 0:
        violations.append("flash_bytes must be positive")
        return violations
    if layout.klog_bytes <= 0 or layout.klog_bytes >= layout.flash_bytes:
        violations.append("klog_bytes must be a proper subset of flash_bytes")
    else:
        fraction = layout.klog_bytes / layout.flash_bytes
        if not KLOG_FRACTION_MIN <= fraction <= KLOG_FRACTION_MAX:
            violations.append(
                f"KLog is {fraction:.1%} of flash; Kangaroo uses "
                f"~{KLOG_FRACTION_TARGET:.0%} "
                f"(accept {KLOG_FRACTION_MIN:.0%}-{KLOG_FRACTION_MAX:.0%})"
            )
    if not layout.klog_partitioned_index:
        violations.append(
            "KLog index must be partitioned (per-partition index keeps "
            "DRAM index cost bounded for tiny objects)"
        )
    if not layout.kset_bloom_filters:
        violations.append(
            "each KSet needs a Bloom filter so lookups that miss KLog "
            "do not read flash for absent objects"
        )
    if layout.collision_threshold < 2:
        violations.append(
            "collision_threshold must be >= 2; flushing a KSet for a "
            "single entry forfeits flush amortization"
        )
    if layout.write_amp_budget < 1.0:
        violations.append("write_amp_budget cannot be below 1.0")
    return violations


def admit(object_bytes: int, tiny_threshold_bytes: int,
          klog_occupancy: float) -> str:
    """Admission decision: 'dram', 'klog', or 'bypass'.

    Tiny objects are the workload Kangaroo targets: they enter via
    KLog. Objects above the tiny threshold bypass the flash cache
    (their per-object index/flush cost is not the bottleneck). A full
    KLog admits nothing until a flush drains it.
    """
    if object_bytes <= 0:
        raise ValueError("object_bytes must be positive")
    if not 0.0 <= klog_occupancy <= 1.0:
        raise ValueError("klog_occupancy must be within [0, 1]")
    if object_bytes > tiny_threshold_bytes:
        return "bypass"
    if klog_occupancy >= 1.0:
        return "bypass"
    return "klog"


def should_flush(colliding_entries: int, collision_threshold: int) -> bool:
    """A KSet flush is due only at/above the collision threshold."""
    if collision_threshold < 2:
        raise ValueError("collision_threshold must be >= 2")
    if colliding_entries < 0:
        raise ValueError("colliding_entries cannot be negative")
    return colliding_entries >= collision_threshold


def write_amplification(logical_bytes: int, klog_bytes_written: int,
                        kset_bytes_written: int) -> float:
    """Flash bytes written per logical byte admitted."""
    if logical_bytes <= 0:
        raise ValueError("logical_bytes must be positive")
    if klog_bytes_written < 0 or kset_bytes_written < 0:
        raise ValueError("written bytes cannot be negative")
    return (klog_bytes_written + kset_bytes_written) / logical_bytes


def check_write_amp_budget(layout: Layout, logical_bytes: int,
                           klog_bytes_written: int,
                           kset_bytes_written: int) -> list[str]:
    amp = write_amplification(logical_bytes, klog_bytes_written,
                              kset_bytes_written)
    if amp > layout.write_amp_budget:
        return [f"write amplification {amp:.2f}x exceeds budget "
                f"{layout.write_amp_budget:.2f}x"]
    return []
