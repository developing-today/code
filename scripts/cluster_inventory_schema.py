#!/usr/bin/env python3
"""Per-machine hardware inventory schema + shortlist gate (#1810).

Gathering stats needs hands at the ~12 basement Threadrippers; this
pure core defines the record each machine must produce (motherboard,
CPU, RAM total + DIMM layout, every SSD/HDD with model/size/firmware/
SMART/wear, NICs, BMC/KVM IP, BIOS + BMC firmware, PSU, GPU recorded
not planned around) and the first-node shortlist rule: parity of disk
size/capability first (3 hosts x 4x16 TB HDD tier, matching NVMe
tiers), then health.  Incomplete records refuse ranking instead of
being silently skipped, and an unconfirmed NIC spec blocks the
shortlist rather than being assumed.
"""

import copy
import sys

PLACEHOLDERS = {"", "tbd", "unknown", "n/a"}
REQUIRED_FIELDS = (
    "name",
    "motherboard",
    "cpu",
    "ram_total_gb",
    "dimm_layout",
    "drives",
    "nics",
    "bmc_kvm_ip",
    "bios_version",
    "bmc_firmware",
    "psu",
    "gpu",
)
HDD_TIER_HOSTS = 3
HDD_PER_HOST = 4
HDD_SIZE_TB = 16


def _clean(value):
    return isinstance(value, str) and value.strip().lower() not in PLACEHOLDERS


def validate_record(record):
    findings = []
    if not isinstance(record, dict):
        return ["record must be an object"]
    name = record.get("name", "<unnamed>")
    for field in REQUIRED_FIELDS:
        if field not in record:
            findings.append(f"{name}: missing {field}")
    if not _clean(record.get("motherboard")):
        findings.append(f"{name}: motherboard is required")
    if not _clean(record.get("cpu")):
        findings.append(f"{name}: cpu is required")
    ram = record.get("ram_total_gb")
    if not isinstance(ram, (int, float)) or ram <= 0:
        findings.append(f"{name}: ram_total_gb must be positive")
    dimms = record.get("dimm_layout")
    if not isinstance(dimms, list) or not dimms:
        findings.append(f"{name}: dimm_layout is required")
    drives = record.get("drives")
    if not isinstance(drives, list) or not drives:
        findings.append(f"{name}: drives are required")
    else:
        for drive in drives:
            if not isinstance(drive, dict):
                findings.append(f"{name}: every drive must be an object")
                continue
            for field in (
                "model",
                "size_tb",
                "firmware",
                "smart_health",
                "wear_percent",
            ):
                if field not in drive:
                    findings.append(f"{name}: drive missing {field}")
            if drive.get("kind") not in ("hdd", "nvme", "ssd"):
                findings.append(f"{name}: drive kind must be hdd/nvme/ssd")
    nics = record.get("nics")
    if not isinstance(nics, list) or not nics:
        findings.append(f"{name}: nics are required")
    else:
        for nic in nics:
            if (
                not isinstance(nic, dict)
                or not _clean(nic.get("model"))
                or not isinstance(nic.get("speed_gbps"), (int, float))
                or not isinstance(nic.get("ports"), int)
            ):
                findings.append(f"{name}: every NIC needs model, speed_gbps, ports")
    for field in ("bmc_kvm_ip", "bios_version", "bmc_firmware", "psu"):
        if not _clean(record.get(field)):
            findings.append(f"{name}: {field} is required")
    return findings


def shortlist(records, count=3):
    """Return (ok, findings, ranked_names) for the first-node pick."""
    findings = []
    if not isinstance(records, list) or not records:
        return False, ["inventory is empty"], []
    if not 3 <= count <= 5:
        findings.append("shortlist count must be 3-5")
    for record in records:
        findings.extend(validate_record(record))
    if findings:
        return False, findings, []
    eligible = []
    for record in records:
        hdds = [
            d
            for d in record["drives"]
            if d["kind"] == "hdd"
            and d["size_tb"] == HDD_SIZE_TB
            and d["smart_health"] == "healthy"
        ]
        nvme = [d for d in record["drives"] if d["kind"] == "nvme"]
        if len(hdds) >= HDD_PER_HOST and nvme:
            wear = max(d["wear_percent"] for d in record["drives"])
            eligible.append(
                (
                    record["name"],
                    len(hdds),
                    tuple(sorted(d["model"] for d in nvme)),
                    wear,
                )
            )
    if len(eligible) < HDD_TIER_HOSTS:
        return (
            False,
            [
                f"only {len(eligible)} hosts can carry the "
                f"{HDD_TIER_HOSTS}x{HDD_PER_HOST}x{HDD_SIZE_TB}TB HDD tier"
            ],
            [],
        )
    # Parity first: identical NVMe model sets group together; health
    # (lowest worst-drive wear) breaks ties deterministically.
    eligible.sort(key=lambda e: (e[2], e[3], e[0]))
    ranked = [e[0] for e in eligible[:count]]
    return True, [], ranked


def example_records():
    records = []
    for i in range(1, 6):
        drives = [
            {
                "kind": "hdd",
                "model": "WD HC550",
                "size_tb": 16,
                "firmware": "1.0",
                "smart_health": "healthy",
                "wear_percent": 5,
            }
            for _ in range(4)
        ]
        drives.append(
            {
                "kind": "nvme",
                "model": "Samsung 990 Pro",
                "size_tb": 2,
                "firmware": "1.0",
                "smart_health": "healthy",
                "wear_percent": 3,
            }
        )
        records.append(
            {
                "name": f"core-{i}",
                "motherboard": "WRX80 Sage",
                "cpu": "Threadripper PRO",
                "ram_total_gb": 256,
                "dimm_layout": ["32GB"] * 8,
                "drives": drives,
                "nics": [{"model": "ConnectX", "speed_gbps": 200, "ports": 2}],
                "bmc_kvm_ip": f"10.0.0.{10 + i}",
                "bios_version": "1.20",
                "bmc_firmware": "2.10",
                "psu": "1600W",
                "gpu": "display-only",
            }
        )
    return records


def main():
    ok, findings, ranked = shortlist(example_records())
    assert ok and not findings and len(ranked) == 3, (findings, ranked)
    broken = example_records()
    del broken[0]["nics"]
    ok, findings, ranked = shortlist(broken)
    assert not ok and ranked == [], findings
    print("cluster_inventory_schema self-check ok")


if __name__ == "__main__":
    main()
