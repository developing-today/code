#!/usr/bin/env python3
"""Deterministic first-node ranking for the basement cluster (#1098).

The ranking itself is online work, but only once the physical
inventory inputs exist.  This pure core therefore refuses to rank an
incomplete census instead of guessing: every machine needs complete
inventory and NIC/switch facts, a condition score, and drive records.
Complete inputs are ordered by the issue's criteria -- identical-ness
(same hardware signature group first), drive quality (Samsung 990 Pro
count, then NVMe capacity), and condition -- with name as the final
deterministic tie-break.  Publication still requires the roadmap
record path and links from the consuming epics.
"""

import copy
import math
import sys
from collections import Counter

CONSUMING_EPICS = {1085, 1086, 1088, 1090}
SIGNATURE_FIELDS = ("model", "cpu", "motherboard", "memory_gb", "nic_model")


def _is_number(value):
    return (
        isinstance(value, (int, float))
        and not isinstance(value, bool)
        and math.isfinite(value)
    )


def _signature(machine):
    return tuple(machine.get(field) for field in SIGNATURE_FIELDS)


def _drive_quality(machine):
    pro_count = 0
    nvme_capacity = 0.0
    for drive in machine.get("drives") or []:
        model = str(drive.get("model", "")).lower()
        if "samsung 990 pro" in model:
            pro_count += 1
        if drive.get("interface") == "nvme" and _is_number(drive.get("capacity_tb")):
            nvme_capacity += drive["capacity_tb"]
    return pro_count, nvme_capacity


def rank_first_nodes(machines, count=3, roadmap_record_path=None, linked_epics=None):
    """Return (ranked, []) or (None, findings) when inputs are incomplete."""
    findings = []
    if count not in (3, 4, 5):
        findings.append("first-node count must be between 3 and 5")
    if not isinstance(roadmap_record_path, str) or not roadmap_record_path.strip():
        findings.append("roadmap_record_path is required for publication")
    linked = set(linked_epics or [])
    missing_links = sorted(CONSUMING_EPICS - linked)
    if missing_links:
        findings.append(
            "consuming epics not linked: " + ", ".join(f"#{n}" for n in missing_links)
        )
    if not isinstance(machines, list) or not machines:
        return None, findings + ["machine inventory is required"]
    if isinstance(count, int) and len(machines) < count:
        findings.append("inventory has fewer machines than requested nodes")

    names = []
    for machine in machines:
        if not isinstance(machine, dict):
            findings.append("every machine record must be an object")
            continue
        name = machine.get("name")
        if not isinstance(name, str) or not name.strip():
            findings.append("every machine needs a name")
            continue
        names.append(name)
        if machine.get("inventory_complete") is not True:
            findings.append(f"{name}: inventory is incomplete")
        if machine.get("nic_complete") is not True:
            findings.append(f"{name}: NIC/switch facts are incomplete")
        for field in SIGNATURE_FIELDS:
            value = machine.get(field)
            if value is None or (isinstance(value, str) and not value.strip()):
                findings.append(f"{name}: {field} is required")
        condition = machine.get("condition_score")
        if not _is_number(condition) or not 0 <= condition <= 100:
            findings.append(f"{name}: condition_score must be 0..100")
        drives = machine.get("drives")
        if not isinstance(drives, list) or not drives:
            findings.append(f"{name}: drive records are required")
        else:
            for drive in drives:
                if (
                    not isinstance(drive, dict)
                    or not str(drive.get("model", "")).strip()
                    or drive.get("health") not in ("passed", "ok")
                ):
                    findings.append(
                        f"{name}: every drive needs a model and passing health"
                    )
                    break
    if len(names) != len(set(names)):
        findings.append("machine names must be unique")
    if findings:
        return None, findings

    group_sizes = Counter(_signature(machine) for machine in machines)

    def sort_key(machine):
        pro_count, nvme_capacity = _drive_quality(machine)
        return (
            -group_sizes[_signature(machine)],
            -pro_count,
            -nvme_capacity,
            -machine["condition_score"],
            machine["name"],
        )

    ranked = []
    for index, machine in enumerate(sorted(machines, key=sort_key)[:count]):
        pro_count, nvme_capacity = _drive_quality(machine)
        group_size = group_sizes[_signature(machine)]
        ranked.append(
            {
                "rank": index + 1,
                "name": machine["name"],
                "group_size": group_size,
                "samsung_990_pro_count": pro_count,
                "nvme_capacity_tb": nvme_capacity,
                "condition_score": machine["condition_score"],
                "reasons": [
                    f"identical-hardware group of {group_size}",
                    f"{pro_count} Samsung 990 Pro drive(s)",
                    f"condition {machine['condition_score']}/100",
                ],
            }
        )
    return ranked, []


def example_machines():
    base = {
        "inventory_complete": True,
        "nic_complete": True,
        "model": "Threadripper workstation",
        "cpu": "Threadripper",
        "motherboard": "Board A",
        "memory_gb": 128,
        "nic_model": "25GbE",
        "drives": [
            {
                "model": "Samsung 990 Pro",
                "interface": "nvme",
                "capacity_tb": 4,
                "health": "passed",
            }
        ],
    }
    machines = []
    for name, condition in (("alpha", 90), ("bravo", 95), ("charlie", 80)):
        machine = copy.deepcopy(base)
        machine.update({"name": name, "condition_score": condition})
        machines.append(machine)
    odd = copy.deepcopy(base)
    odd.update({"name": "delta", "condition_score": 100, "motherboard": "Board B"})
    machines.append(odd)
    return machines


def _self_check():
    ranked, findings = rank_first_nodes(
        example_machines(),
        count=3,
        roadmap_record_path="planning/roadmaps/basement-cluster.md",
        linked_epics=CONSUMING_EPICS,
    )
    assert findings == []
    assert [row["name"] for row in ranked] == ["bravo", "alpha", "charlie"]
    print("cluster_first_node_ranking self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
