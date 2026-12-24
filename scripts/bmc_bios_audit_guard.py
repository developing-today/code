#!/usr/bin/env python3
"""Audit-record guard for #1811: BMC/BIOS configuration audit.

The core machines share one motherboard/CPU spec and should be
setting-identical. An audit record is only trustworthy when every core
machine names its BMC/KVM address, BIOS + BMC firmware, the access
method used (Redfish preferred; KVM screenshot + OCR/template-match as
the declared fallback), and every divergence from the golden profile is
either fixed or recorded -- undocumented divergence is the failure mode
this issue exists to eliminate. The verified settings must be emitted
as a reappliable config in git, and routine re-verification must be
scheduled with a named drift-report destination.
"""

from __future__ import annotations

ACCESS_METHODS = {"redfish", "ipmi", "kvm-screenshot"}
PLACEHOLDERS = {"", "unknown", "tbd", "n/a", "none", "?"}


def _blank(value):
    return value is None or str(value).strip().lower() in PLACEHOLDERS


def evaluate(record):
    findings = []
    if _blank(record.get("golden_profile_ref")):
        findings.append({"code": "audit-no-golden-profile"})
    machines = record.get("machines") or []
    if not machines:
        findings.append({"code": "audit-no-machines"})
    seen_ips = {}
    for machine in machines:
        name = machine.get("name")
        for field, code in (
            ("bmc_ip", "audit-machine-no-bmc-ip"),
            ("bios_firmware", "audit-machine-no-bios-firmware"),
            ("bmc_firmware", "audit-machine-no-bmc-firmware"),
        ):
            if _blank(machine.get(field)):
                findings.append({"code": code, "machine": name})
        ip = machine.get("bmc_ip")
        if ip and ip in seen_ips:
            findings.append(
                {
                    "code": "audit-duplicate-bmc-ip",
                    "machine": name,
                    "other": seen_ips[ip],
                }
            )
        elif ip:
            seen_ips[ip] = name
        method = machine.get("access_method")
        if method not in ACCESS_METHODS:
            findings.append(
                {
                    "code": "audit-unknown-access-method",
                    "machine": name,
                    "method": method,
                }
            )
        elif method == "kvm-screenshot" and not machine.get("screenshot_evidence"):
            # Screenshot verification without captured evidence is a claim,
            # not a verification.
            findings.append(
                {"code": "audit-screenshot-without-evidence", "machine": name}
            )
        for divergence in machine.get("divergences") or []:
            if divergence.get("disposition") not in ("fixed", "recorded"):
                findings.append(
                    {
                        "code": "audit-divergence-undispositioned",
                        "machine": name,
                        "setting": divergence.get("setting"),
                    }
                )
        # Setting-identical core spec: a machine whose settings hash differs
        # from the golden hash must carry at least one named divergence.
        golden_hash = record.get("golden_settings_hash")
        if (
            golden_hash
            and machine.get("settings_hash")
            and machine["settings_hash"] != golden_hash
            and not machine.get("divergences")
        ):
            findings.append(
                {"code": "audit-settings-differ-unexplained", "machine": name}
            )
    if _blank(record.get("reappliable_config_ref")):
        findings.append({"code": "audit-no-reappliable-config"})
    schedule = record.get("reverification") or {}
    if _blank(schedule.get("cadence")):
        findings.append({"code": "audit-no-reverification-cadence"})
    if _blank(schedule.get("drift_report_destination")):
        findings.append({"code": "audit-no-drift-report-destination"})
    return findings


def self_check():
    good = {
        "golden_profile_ref": "cluster/golden-bios-profile.yaml",
        "golden_settings_hash": "abc",
        "reappliable_config_ref": "cluster/bmc-settings.yaml",
        "reverification": {
            "cadence": "weekly",
            "drift_report_destination": "issue #1811",
        },
        "machines": [
            {
                "name": "node-1",
                "bmc_ip": "10.0.0.11",
                "bios_firmware": "2.1",
                "bmc_firmware": "1.4",
                "access_method": "redfish",
                "settings_hash": "abc",
                "divergences": [],
            }
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    return True


if __name__ == "__main__":
    self_check()
    print("bmc_bios_audit_guard self-check OK")
