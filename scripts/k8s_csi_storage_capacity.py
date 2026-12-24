#!/usr/bin/env python3
"""CSIStorageCapacity scheduler-fallback spec checks (#27142).

Kubernetes CSI capacity tracking (CSIDriver.spec.storageCapacity):
when enabled, the scheduler consults CSIStorageCapacity objects.
`capacity` is the aggregate available bytes for a topology segment;
`maximumVolumeSize` is the largest single volume that can be created
there -- a distinct bound, not another spelling of aggregate capacity.
Missing, unset, and zero capacity are uniformly unschedulable; when
capacity tracking is disabled the scheduler falls back to ignoring
these objects entirely.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class CapacityObject:
    capacity_bytes: int | None = None  # aggregate; None = unset
    maximum_volume_bytes: int | None = None  # per-volume bound


def check_object(obj: CapacityObject) -> list[str]:
    violations = []
    if obj.capacity_bytes is not None and obj.capacity_bytes < 0:
        violations.append("capacity cannot be negative")
    if obj.maximum_volume_bytes is not None:
        if obj.maximum_volume_bytes < 0:
            violations.append("maximumVolumeSize cannot be negative")
        elif (
            obj.capacity_bytes is not None
            and obj.maximum_volume_bytes > obj.capacity_bytes
        ):
            violations.append(
                "maximumVolumeSize exceeds aggregate capacity; the two "
                "fields bound different things and a per-volume bound "
                "above the aggregate is a modelling error"
            )
    return violations


def schedule(
    request_bytes: int, storage_capacity_enabled: bool, obj: CapacityObject | None
) -> str:
    """Return 'schedulable', 'unschedulable', or 'fallback'.

    'fallback' = capacity tracking disabled, so the scheduler does
    not consult CSIStorageCapacity at all for this decision.
    """
    if request_bytes <= 0:
        raise ValueError("request_bytes must be positive")
    if not storage_capacity_enabled:
        return "fallback"
    # Missing object, unset capacity, and zero capacity are the same:
    # no proven room in this segment.
    if obj is None or not obj.capacity_bytes:
        return "unschedulable"
    if request_bytes > obj.capacity_bytes:
        return "unschedulable"
    if (
        obj.maximum_volume_bytes is not None
        and request_bytes > obj.maximum_volume_bytes
    ):
        # Aggregate room exists, but no single volume that large can
        # be created in this segment.
        return "unschedulable"
    return "schedulable"
