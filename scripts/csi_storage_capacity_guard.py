#!/usr/bin/env python3
"""CSIStorageCapacity scheduling validation model (#25894).

Encodes the WaitForFirstConsumer filter rules a scheduler must respect:
the effective capacity is maximumVolumeSize when set, falling back to
capacity; when both are unset the object proves nothing and is treated as
insufficient. nodeTopology nil (field absent) means "applies everywhere",
while {} (present but empty) is a selector that matches no node -- the two
must never be conflated.
"""

import sys

MISSING = object()


def effective_capacity(obj):
    """Bytes the object can prove, or None when it proves nothing."""
    maximum = obj.get("maximumVolumeSize")
    if maximum is not None:
        return maximum
    return obj.get("capacity")


def topology_applies(obj, node_labels):
    """True when the object's nodeTopology selects this node.

    Absent nodeTopology applies to every node. A present selector must
    match: every matchLabels entry equal, and an empty selector {} matches
    nothing (it is not the same as absent).
    """
    selector = obj.get("nodeTopology", MISSING)
    if selector is MISSING or selector is None:
        return True
    labels = selector.get("matchLabels") or {}
    if not labels:
        return False
    return all(node_labels.get(k) == v for k, v in labels.items())


def fits(obj, request_bytes, node_labels=None):
    """WaitForFirstConsumer verdict for one CSIStorageCapacity object."""
    if request_bytes is None or request_bytes <= 0:
        return False
    if not topology_applies(obj, node_labels or {}):
        return False
    capacity = effective_capacity(obj)
    if capacity is None:
        return False
    return request_bytes <= capacity


def audit_objects(objects):
    findings = []
    for obj in objects:
        name = obj.get("name", "<unnamed>")
        if effective_capacity(obj) is None:
            findings.append(
                f"{name}: neither maximumVolumeSize nor capacity set; "
                "proves no capacity and must not satisfy scheduling"
            )
        selector = obj.get("nodeTopology", MISSING)
        if (
            selector is not MISSING
            and selector is not None
            and not (selector.get("matchLabels") or {})
        ):
            findings.append(
                f"{name}: nodeTopology present but empty ({{}}) selects no node; "
                "omit the field to apply everywhere"
            )
        maximum, capacity = obj.get("maximumVolumeSize"), obj.get("capacity")
        if maximum is not None and capacity is not None and maximum > capacity:
            findings.append(
                f"{name}: maximumVolumeSize exceeds capacity; the larger bound wins "
                "and overstates provable space"
            )
    return findings


def self_check():
    assert effective_capacity({"capacity": 10}) == 10
    assert effective_capacity({"capacity": 10, "maximumVolumeSize": 4}) == 4
    assert effective_capacity({}) is None
    assert fits({"capacity": 10}, 10)
    assert not fits({}, 1)
    assert topology_applies({}, {"zone": "a"})
    assert not topology_applies({"nodeTopology": {}}, {"zone": "a"})
    print("csi_storage_capacity_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
    else:
        print(__doc__)
