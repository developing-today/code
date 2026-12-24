#!/usr/bin/env python3
"""BIOS/BMC version+settings matrix completeness and outliers (#1099).

The live capture needs hands at the core machines; this pure core defines
when a captured matrix may be committed to hardware-doc and highlights
outliers mechanically: a machine missing BIOS version, BMC ('ASM')
firmware version, or a full settings capture makes the matrix
incomplete (never silently dropped), and within a vendor/model group a
version or setting held by a strict minority is an outlier that must be
named, not averaged away.  It invents no versions.
"""

import copy
import sys
from collections import Counter

PLACEHOLDERS = {"", "tbd", "unknown", "latest", "n/a", "none"}


def _clean(value):
    return isinstance(value, str) and value.strip().lower() not in PLACEHOLDERS


def evaluate_firmware_matrix(matrix):
    """Return (complete, findings, outliers) for a captured matrix."""
    findings, outliers = [], []
    if not isinstance(matrix, dict):
        return False, ["matrix must be an object"], []
    if matrix.get("source_issue") != 1099:
        findings.append("matrix must record source_issue 1099")
    if not _clean(matrix.get("captured_at")):
        findings.append("matrix must record captured_at")
    if not _clean(matrix.get("capture_method")):
        findings.append("matrix must record capture_method (KVM/BMC/...)")
    machines = matrix.get("machines")
    if not isinstance(machines, list) or not machines:
        return False, findings + ["matrix has no machines"], []
    seen = set()
    groups = {}
    for machine in machines:
        if not isinstance(machine, dict):
            findings.append("every machine must be an object")
            continue
        name = machine.get("name")
        if not _clean(name):
            findings.append("every machine needs a name")
            continue
        if name in seen:
            findings.append(f"{name}: duplicate machine record")
        seen.add(name)
        vendor, model = machine.get("vendor"), machine.get("model")
        if not _clean(vendor) or not _clean(model):
            findings.append(f"{name}: vendor and model are required")
            continue
        for kind in ("bios_version", "bmc_version"):
            if not _clean(machine.get(kind)):
                findings.append(f"{name}: {kind} is required")
        settings = machine.get("settings")
        if not isinstance(settings, dict) or not settings:
            findings.append(f"{name}: full settings capture is required")
            settings = {}
        for key, value in settings.items():
            if not _clean(str(value)):
                findings.append(f"{name}: setting {key} has no captured value")
        groups.setdefault((vendor, model), []).append(machine)
    # Outliers: within a vendor/model group of >=3, a version or setting
    # value held by a strict minority (< half) is highlighted by name.
    for (vendor, model), members in sorted(groups.items()):
        if len(members) < 3:
            continue
        fields = ["bios_version", "bmc_version"]
        setting_keys = set()
        for m in members:
            setting_keys.update((m.get("settings") or {}).keys())
        fields += [f"settings.{k}" for k in sorted(setting_keys)]
        for field in fields:
            values = {}
            for m in members:
                if field.startswith("settings."):
                    v = (m.get("settings") or {}).get(field[9:])
                else:
                    v = m.get(field)
                if _clean(str(v)) if v is not None else False:
                    values[m["name"]] = str(v)
            if len(values) < 3:
                continue
            counts = Counter(values.values())
            if len(counts) == 1:
                continue
            for name, value in sorted(values.items()):
                if counts[value] * 2 < len(values):
                    outliers.append(
                        f"{name}: {field}={value} is a minority outlier in "
                        f"{vendor} {model} ({counts[value]}/{len(values)})"
                    )
    complete = not findings
    if complete and outliers and matrix.get("outliers_highlighted") is not True:
        findings.append("outliers exist but are not highlighted in the record")
        complete = False
    return complete, findings, outliers


def example_matrix():
    machines = []
    for i in range(1, 5):
        machines.append(
            {
                "name": f"core-{i}",
                "vendor": "ASRockRack",
                "model": "WRX80",
                "bios_version": "1.20",
                "bmc_version": "2.10",
                "settings": {
                    "boot_order": "nvme",
                    "virtualization": "on",
                    "power_recovery": "last-state",
                },
            }
        )
    machines[3]["bios_version"] = "1.10"
    return {
        "source_issue": 1099,
        "captured_at": "2026-12-24",
        "capture_method": "KVM screenshot + BMC export",
        "outliers_highlighted": True,
        "machines": machines,
    }


def main():
    complete, findings, outliers = evaluate_firmware_matrix(example_matrix())
    assert complete and not findings, findings
    assert len(outliers) == 1 and "core-4" in outliers[0], outliers
    print("cluster_firmware_matrix self-check ok")


if __name__ == "__main__":
    main()
