#!/usr/bin/env python3
"""Golden firmware/settings baseline completeness gate (#1100).

The baseline may not be invented ahead of the #1099 BIOS/BMC matrix.
This pure gate enforces that ordering: publication is refused unless
the source matrix is complete, every observed setting is covered by a
baseline value or a named vendor exception, target BIOS/BMC versions
actually occur in the matrix for that vendor/model, and vendor
divergence (notably Dell) is recorded explicitly instead of silently
averaged away.  It defines no values itself.
"""

import copy
import sys

REQUIRED_SETTINGS = (
    "boot_order",
    "virtualization",
    "power_recovery",
    "fan_policy",
    "remote_access",
)
PLACEHOLDERS = {"", "tbd", "unknown", "latest", "n/a"}


def _clean(value):
    return isinstance(value, str) and value.strip().lower() not in PLACEHOLDERS


def validate_firmware_baseline(matrix, baseline):
    """Return (True, []) only for a publishable, source-backed baseline."""
    findings = []
    if not isinstance(matrix, dict) or not isinstance(baseline, dict):
        return False, ["matrix and baseline must be objects"]
    if matrix.get("source_issue") != 1099:
        findings.append("source matrix must come from #1099")
    if matrix.get("complete") is not True:
        findings.append("source matrix is incomplete; baseline refused")
    machines = matrix.get("machines")
    if not isinstance(machines, list) or not machines:
        return False, findings + ["source matrix has no machines"]

    vendors = set()
    observed_settings = set()
    observed_versions = {}
    for machine in machines:
        if not isinstance(machine, dict):
            findings.append("every matrix machine must be an object")
            continue
        name = machine.get("name", "<unnamed>")
        vendor = machine.get("vendor")
        model = machine.get("model")
        if not _clean(vendor) or not _clean(model):
            findings.append(f"{name}: vendor and model are required")
            continue
        vendors.add(vendor)
        for kind in ("bios_version", "bmc_version"):
            if not _clean(machine.get(kind)):
                findings.append(f"{name}: {kind} is required")
            else:
                observed_versions.setdefault((vendor, model, kind), set()).add(
                    machine[kind]
                )
        settings = machine.get("settings")
        if not isinstance(settings, dict):
            findings.append(f"{name}: settings matrix is required")
            continue
        for setting in REQUIRED_SETTINGS:
            if not _clean(settings.get(setting)):
                findings.append(f"{name}: setting {setting} is missing")
        observed_settings.update(settings)

    if baseline.get("document_committed") is not True:
        findings.append("baseline document must be committed")
    if not _clean(baseline.get("document_path")):
        findings.append("baseline document_path is required")

    targets = baseline.get("target_versions")
    if not isinstance(targets, list) or not targets:
        findings.append("target_versions are required")
        targets = []
    target_keys = set()
    for target in targets:
        if not isinstance(target, dict):
            findings.append("every target version must be an object")
            continue
        key = (target.get("vendor"), target.get("model"))
        target_keys.add(key)
        for kind in ("bios_version", "bmc_version"):
            value = target.get(kind)
            if not _clean(value):
                findings.append(f"{key}: target {kind} is required")
            elif value not in observed_versions.get((key[0], key[1], kind), set()):
                findings.append(
                    f"{key}: target {kind} {value} is not in the "
                    "source matrix; refusing an invented value"
                )
    matrix_keys = {
        (m.get("vendor"), m.get("model")) for m in machines if isinstance(m, dict)
    }
    for key in sorted(matrix_keys - target_keys, key=str):
        findings.append(f"{key}: no target versions in baseline")

    settings = baseline.get("settings")
    if not isinstance(settings, dict):
        return False, findings + ["baseline settings are required"]
    for setting in sorted(set(REQUIRED_SETTINGS) | observed_settings):
        rule = settings.get(setting)
        if not isinstance(rule, dict):
            findings.append(f"setting {setting}: no value or exception")
            continue
        value = rule.get("value")
        exceptions = rule.get("exceptions") or {}
        if not isinstance(exceptions, dict):
            findings.append(f"setting {setting}: exceptions must be an object")
            continue
        for vendor, exception in exceptions.items():
            if (
                not isinstance(exception, dict)
                or not _clean(exception.get("value"))
                or not _clean(exception.get("reason"))
            ):
                findings.append(
                    f"setting {setting}: {vendor} exception needs a value and a reason"
                )
        if not _clean(value):
            missing = sorted(vendors - set(exceptions))
            if missing:
                findings.append(
                    f"setting {setting}: no shared value and no "
                    f"exception for {', '.join(missing)}"
                )
        # Divergence present in the matrix must be named, not hidden
        # behind the shared value.
        for machine in machines:
            if not isinstance(machine, dict):
                continue
            observed = (machine.get("settings") or {}).get(setting)
            vendor = machine.get("vendor")
            if (
                _clean(value)
                and _clean(observed)
                and observed != value
                and vendor not in exceptions
            ):
                findings.append(
                    f"setting {setting}: {vendor} diverges in the matrix "
                    "but has no named exception"
                )
                break
    return not findings, findings


def example_matrix_and_baseline():
    settings = {
        "boot_order": "nvme-first",
        "virtualization": "enabled",
        "power_recovery": "always-on",
        "fan_policy": "balanced",
        "remote_access": "bmc-only",
    }
    dell_settings = dict(settings, fan_policy="dell-thermal-profile")
    matrix = {
        "source_issue": 1099,
        "complete": True,
        "machines": [
            {
                "name": "node-1",
                "vendor": "Generic",
                "model": "TRX50",
                "bios_version": "1.2",
                "bmc_version": "3.4",
                "settings": dict(settings),
            },
            {
                "name": "node-2",
                "vendor": "Dell",
                "model": "Precision",
                "bios_version": "2.0",
                "bmc_version": "5.0",
                "settings": dell_settings,
            },
        ],
    }
    baseline_settings = {name: {"value": value} for name, value in settings.items()}
    baseline_settings["fan_policy"]["exceptions"] = {
        "Dell": {
            "value": "dell-thermal-profile",
            "reason": "Dell firmware exposes no balanced profile",
        },
    }
    baseline = {
        "document_committed": True,
        "document_path": "planning/cluster/firmware-baseline.md",
        "target_versions": [
            {
                "vendor": "Generic",
                "model": "TRX50",
                "bios_version": "1.2",
                "bmc_version": "3.4",
            },
            {
                "vendor": "Dell",
                "model": "Precision",
                "bios_version": "2.0",
                "bmc_version": "5.0",
            },
        ],
        "settings": baseline_settings,
    }
    return matrix, baseline


def _self_check():
    matrix, baseline = example_matrix_and_baseline()
    assert validate_firmware_baseline(matrix, baseline) == (True, [])
    incomplete = copy.deepcopy(matrix)
    incomplete["complete"] = False
    assert not validate_firmware_baseline(incomplete, baseline)[0]
    print("cluster_firmware_baseline_gate self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
