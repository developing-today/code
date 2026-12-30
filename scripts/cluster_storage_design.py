#!/usr/bin/env python3
"""Storage design and drive-passport gate for the basement cluster (#1085).

The physical work -- installing drives and assembling pools -- remains
on the issue.  This pure policy core makes the online half checkable:
a storage layout may not be called validated unless every drive has a
passport with baseline SMART/firmware evidence, the three sketched
tiers match their stated topology, the first node's drives are marked
installed, and the layout is committed as config rather than folklore.
HashiCorp tooling is banned programme-wide and is rejected anywhere in
the design record.
"""

import copy
import math
import sys

REQUIRED_TIERS = ("hdd", "nvme", "mid")


def _is_number(value):
    return (
        isinstance(value, (int, float))
        and not isinstance(value, bool)
        and math.isfinite(value)
    )


def _strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from _strings(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            yield from _strings(item)


def _drive_findings(drives):
    findings = []
    by_serial = {}
    if not isinstance(drives, list) or not drives:
        return {}, ["drives must be a non-empty list of passports"]
    for drive in drives:
        if not isinstance(drive, dict):
            findings.append("every drive passport must be an object")
            continue
        serial = drive.get("serial")
        if not isinstance(serial, str) or not serial.strip():
            findings.append("every drive passport needs a serial")
            continue
        if serial in by_serial:
            findings.append(f"duplicate drive serial: {serial}")
        by_serial[serial] = drive
        for field in ("host", "model", "firmware"):
            if not isinstance(drive.get(field), str) or not drive[field].strip():
                findings.append(f"drive {serial}: {field} is required")
        if not _is_number(drive.get("capacity_tb")) or drive["capacity_tb"] <= 0:
            findings.append(f"drive {serial}: capacity_tb must be positive")
        smart = drive.get("smart_baseline")
        if not isinstance(smart, dict):
            findings.append(f"drive {serial}: SMART baseline is required")
        else:
            if smart.get("health") not in ("passed", "ok"):
                findings.append(f"drive {serial}: SMART baseline health must pass")
            if (
                not isinstance(smart.get("captured_at"), str)
                or not smart["captured_at"].strip()
            ):
                findings.append(f"drive {serial}: SMART baseline needs captured_at")
            hours = smart.get("power_on_hours")
            if not _is_number(hours) or hours < 0:
                findings.append(f"drive {serial}: power_on_hours must be recorded")
    return by_serial, findings


def validate_storage_design(design):
    """Return (True, []) only for a complete, internally consistent design."""
    if not isinstance(design, dict):
        return False, ["storage design must be an object"]
    findings = []
    if any("hashicorp" in text.lower() for text in _strings(design)):
        findings.append("HashiCorp tooling is banned")
    if design.get("design_status") not in ("validated", "revised"):
        findings.append("design_status must be validated or revised")
    if not isinstance(design.get("rationale"), str) or not design["rationale"].strip():
        findings.append("design rationale is required")
    if design.get("config_committed") is not True:
        findings.append("pool layout must be committed as config")
    if (
        not isinstance(design.get("config_path"), str)
        or not design["config_path"].strip()
    ):
        findings.append("config_path is required")

    drives, drive_findings = _drive_findings(design.get("drives"))
    findings.extend(drive_findings)
    tiers = design.get("tiers")
    if not isinstance(tiers, dict):
        return False, findings + ["tiers must be an object"]
    for tier in REQUIRED_TIERS:
        if not isinstance(tiers.get(tier), dict):
            findings.append(f"tier {tier} is required")

    assigned = {}
    for tier_name, tier in tiers.items():
        if not isinstance(tier, dict):
            continue
        serials = tier.get("drive_serials")
        if not isinstance(serials, list) or not serials:
            findings.append(f"tier {tier_name}: drive_serials are required")
            continue
        if len(serials) != len(set(serials)):
            findings.append(f"tier {tier_name}: duplicate drive serial")
        for serial in serials:
            if serial not in drives:
                findings.append(f"tier {tier_name}: unknown drive serial {serial}")
            elif serial in assigned:
                findings.append(
                    f"drive {serial} assigned to both "
                    f"{assigned[serial]} and {tier_name}"
                )
            else:
                assigned[serial] = tier_name

    hdd = tiers.get("hdd") or {}
    if hdd.get("layout") != "raid10":
        findings.append("hdd tier layout must be raid10")
    if hdd.get("purpose") != "rustfs-cold":
        findings.append("hdd tier purpose must be rustfs-cold")
    hdd_hosts = {}
    for serial in hdd.get("drive_serials") or []:
        drive = drives.get(serial)
        if drive:
            hdd_hosts.setdefault(drive.get("host"), []).append(drive)
            if drive.get("capacity_tb") != 16:
                findings.append(f"hdd drive {serial} must be 16 TB")
    if len(hdd_hosts) != 3 or any(len(v) != 4 for v in hdd_hosts.values()):
        findings.append("hdd tier must be 3 hosts x 4 drives")

    nvme = tiers.get("nvme") or {}
    for serial in nvme.get("drive_serials") or []:
        drive = drives.get(serial)
        if drive and "samsung 990" not in str(drive.get("model", "")).lower():
            findings.append(f"nvme drive {serial} must be a Samsung 990")

    mid = tiers.get("mid") or {}
    if mid.get("layout") != "raid100":
        findings.append("mid tier layout must be raid100")
    if mid.get("stripe_width") != 3 or mid.get("mirror_width") != 2:
        findings.append("mid tier must stripe x3 and mirror x2")
    mid_count = len(mid.get("drive_serials") or [])
    if mid_count < 6 or mid_count % 6:
        findings.append("mid tier drive count must be a multiple of 6")

    first_node = design.get("first_node")
    if not isinstance(first_node, str) or not first_node.strip():
        findings.append("first_node is required")
    else:
        first_drives = [d for d in drives.values() if d.get("host") == first_node]
        if not first_drives:
            findings.append("first_node has no drive passports")
        for drive in first_drives:
            if drive.get("installed") is not True:
                findings.append(
                    f"first-node drive {drive.get('serial')} is not marked installed"
                )
    return not findings, findings


def example_design():
    drives = []
    serials = {"hdd": [], "nvme": [], "mid": []}
    for host_index in range(3):
        host = f"node-{host_index + 1}"
        for drive_index in range(4):
            serial = f"HDD-{host_index}-{drive_index}"
            serials["hdd"].append(serial)
            drives.append(
                {
                    "serial": serial,
                    "host": host,
                    "model": "WD Ultrastar",
                    "capacity_tb": 16,
                    "firmware": "1.0",
                    "installed": True,
                    "smart_baseline": {
                        "health": "passed",
                        "captured_at": "2026-12-24T00:00:00Z",
                        "power_on_hours": 10,
                    },
                }
            )
    for index in range(3):
        serial = f"NVME-{index}"
        serials["nvme"].append(serial)
        drives.append(
            {
                "serial": serial,
                "host": f"node-{index + 1}",
                "model": "Samsung 990 Pro",
                "capacity_tb": 4,
                "firmware": "2.0",
                "installed": True,
                "smart_baseline": {
                    "health": "passed",
                    "captured_at": "2026-12-24T00:00:00Z",
                    "power_on_hours": 20,
                },
            }
        )
    for index in range(6):
        serial = f"MID-{index}"
        serials["mid"].append(serial)
        drives.append(
            {
                "serial": serial,
                "host": f"node-{index % 3 + 1}",
                "model": "Enterprise SSD",
                "capacity_tb": 8,
                "firmware": "3.0",
                "installed": True,
                "smart_baseline": {
                    "health": "passed",
                    "captured_at": "2026-12-24T00:00:00Z",
                    "power_on_hours": 30,
                },
            }
        )
    return {
        "design_status": "validated",
        "rationale": "Topology checked against passported inventory.",
        "config_committed": True,
        "config_path": "planning/cluster/storage.yaml",
        "first_node": "node-1",
        "drives": drives,
        "tiers": {
            "hdd": {
                "layout": "raid10",
                "purpose": "rustfs-cold",
                "drive_serials": serials["hdd"],
            },
            "nvme": {"layout": "replicated", "drive_serials": serials["nvme"]},
            "mid": {
                "layout": "raid100",
                "stripe_width": 3,
                "mirror_width": 2,
                "drive_serials": serials["mid"],
            },
        },
    }


def _self_check():
    design = example_design()
    assert validate_storage_design(design) == (True, [])
    broken = copy.deepcopy(design)
    broken["config_committed"] = False
    assert not validate_storage_design(broken)[0]
    print("cluster_storage_design self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
