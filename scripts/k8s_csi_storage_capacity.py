#!/usr/bin/env python3
"""Kubernetes CSIStorageCapacity scheduling model (#27142).

Distinguishes the two capacity figures a CSI driver publishes in a
``CSIStorageCapacity`` object (storage.k8s.io/v1):

* ``spec.capacity`` -- aggregate bytes available for new volumes
  in the topology segment, and
* ``spec.maximumVolumeSize`` -- the largest *single* volume that
  can be provisioned there.

Conflating them over-schedules: a request can fit the aggregate
and still exceed the maximum single-volume size.  When the
``CSIDriver`` sets ``spec.storageCapacity: true`` the scheduler
treats a missing capacity object -- and a missing, unset, or zero
``capacity`` -- uniformly as unschedulable for that segment;
there is no fallback to "assume infinite".  Only with
``storageCapacity`` disabled does capacity tracking fall back to
not constraining placement at all.
"""

import re

_QUANTITY = re.compile(r"^([0-9]+(?:\.[0-9]+)?)(Ki|Mi|Gi|Ti|Pi|K|M|G|T|P)?$")
_MULTIPLIERS = {
    None: 1, "K": 10**3, "M": 10**6, "G": 10**9, "T": 10**12,
    "P": 10**15, "Ki": 1024, "Mi": 1024**2, "Gi": 1024**3,
    "Ti": 1024**4, "Pi": 1024**5,
}


def parse_quantity(value):
    """Parse a k8s resource quantity (or int bytes) to int bytes."""
    if value is None:
        return None
    if isinstance(value, bool):
        raise ValueError("boolean is not a quantity")
    if isinstance(value, int):
        return value
    match = _QUANTITY.match(str(value).strip())
    if not match:
        raise ValueError(f"unparsable quantity: {value!r}")
    number = float(match.group(1)) * _MULTIPLIERS[match.group(2)]
    if number != int(number):
        raise ValueError(f"quantity is not a whole byte count: {value!r}")
    return int(number)


def _spec(obj):
    return dict((obj or {}).get("spec") or {})


def validate_capacity_object(obj, driver):
    """Return (errors, warnings) for one CSIStorageCapacity object."""
    errors, warnings = [], []
    spec = _spec(obj)
    if not spec.get("storageClassName"):
        errors.append("spec.storageClassName is required")
    topology = spec.get("nodeTopology")
    if not topology or not (topology.get("matchLabels") or {}):
        errors.append("spec.nodeTopology.matchLabels is required")
    try:
        capacity = parse_quantity(spec.get("capacity"))
        maximum = parse_quantity(spec.get("maximumVolumeSize"))
    except ValueError as exc:
        errors.append(str(exc))
        return errors, warnings
    if capacity is not None and capacity < 0:
        errors.append("spec.capacity must not be negative")
    if maximum is not None and maximum < 0:
        errors.append("spec.maximumVolumeSize must not be negative")
    if capacity is not None and maximum is not None and maximum > capacity:
        errors.append(
            "spec.maximumVolumeSize exceeds spec.capacity: the largest "
            "single volume cannot exceed aggregate capacity"
        )
    if not _spec(driver).get("storageCapacity"):
        warnings.append(
            "CSIDriver.spec.storageCapacity is disabled; this object "
            "does not constrain scheduling"
        )
    elif capacity is None:
        warnings.append(
            "spec.capacity unset: segment is unschedulable while "
            "storageCapacity is enabled"
        )
    return errors, warnings


def topology_matches(obj, node_labels):
    """True when the object's nodeTopology selects these labels."""
    labels = _spec(obj).get("nodeTopology", {}).get("matchLabels") or {}
    node_labels = dict(node_labels or {})
    return all(node_labels.get(k) == v for k, v in labels.items())


def schedulable(driver, capacity_obj, request):
    """Return (bool, reason) for placing one volume request.

    ``request`` is bytes or a quantity string.  ``capacity_obj``
    may be None (driver published nothing for the segment).
    """
    request = parse_quantity(request)
    if request is None or request <= 0:
        return False, "volume request must be a positive size"
    if not _spec(driver).get("storageCapacity"):
        return True, "storageCapacity disabled: capacity not tracked"
    if capacity_obj is None:
        return False, "no CSIStorageCapacity object for this segment"
    spec = _spec(capacity_obj)
    capacity = parse_quantity(spec.get("capacity"))
    if not capacity:  # missing, unset, and zero are one case
        return False, "capacity missing/unset/zero: unschedulable"
    maximum = parse_quantity(spec.get("maximumVolumeSize"))
    effective_max = capacity if maximum is None else maximum
    if not effective_max:
        return False, "maximumVolumeSize is zero: no volume fits"
    if request > effective_max:
        return False, (
            f"request {request} exceeds maximumVolumeSize "
            f"{effective_max} (aggregate capacity is {capacity})"
        )
    if request > capacity:
        return False, f"request {request} exceeds capacity {capacity}"
    return True, "fits maximumVolumeSize and aggregate capacity"
