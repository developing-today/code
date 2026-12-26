#!/usr/bin/env python3
"""Routine KVM verification + reappliable config core (#1102).

The live check needs KVM reachability and the #1100 golden baseline;
this pure core pins its decision logic: every device must be registered
by address (the fleet joins by adding an address), a device is due only
on its schedule, observed settings are compared against the baseline
with drift named per setting, a reappliable config is emitted only for
drifted settings (never a blind full rewrite), an unreachable device is
a finding rather than a pass, and the acceptance test -- a deliberate
setting change caught as drift -- is a first-class verdict.
"""

import copy
import sys

PLACEHOLDERS = {"", "tbd", "unknown", "n/a"}


def _clean(value):
    return isinstance(value, str) and value.strip().lower() not in PLACEHOLDERS


def evaluate_kvm_check(registry, baseline, observations, now_hours):
    """Return (ok, findings, drift, reapply) for one scheduled pass."""
    findings, drift, reapply = [], {}, {}
    if not isinstance(registry, list) or not registry:
        return False, ["device registry is empty"], drift, reapply
    if not isinstance(baseline, dict) or not baseline:
        return False, ["golden baseline (#1100) is required"], drift, reapply
    if not isinstance(observations, dict):
        return False, ["observations must be an object"], drift, reapply
    seen = set()
    for device in registry:
        if not isinstance(device, dict):
            findings.append("every device must be an object")
            continue
        name = device.get("name")
        if not _clean(name):
            findings.append("every device needs a name")
            continue
        if name in seen:
            findings.append(f"{name}: duplicate device registration")
        seen.add(name)
        if not _clean(device.get("kvm_address")):
            findings.append(f"{name}: KVM address is required")
            continue
        interval = device.get("interval_hours")
        last = device.get("last_checked_hours_ago")
        if not isinstance(interval, (int, float)) or interval <= 0:
            findings.append(f"{name}: positive interval_hours is required")
            continue
        if not isinstance(last, (int, float)) or last < 0:
            findings.append(f"{name}: last_checked_hours_ago is required")
            continue
        if last < interval:
            continue  # not due this pass; absence of observation is fine
        obs = observations.get(name)
        if obs is None:
            findings.append(f"{name}: due but no observation recorded")
            continue
        if obs.get("reachable") is not True:
            findings.append(f"{name}: KVM unreachable; not a pass")
            continue
        if not _clean(obs.get("screenshot_ref")):
            findings.append(f"{name}: screenshot evidence is required")
            continue
        observed = obs.get("settings")
        if not isinstance(observed, dict):
            findings.append(f"{name}: observed settings are required")
            continue
        for key, expected in sorted(baseline.items()):
            actual = observed.get(key)
            if actual != expected:
                drift.setdefault(name, []).append(
                    f"{key}: baseline={expected!r} observed={actual!r}"
                )
                reapply.setdefault(name, {})[key] = expected
        for key in sorted(observed):
            if key not in baseline:
                findings.append(
                    f"{name}: observed setting {key} is not in the baseline"
                )
    return not findings, findings, drift, reapply


def deliberate_change_caught(registry, baseline, observations, device, setting):
    """Acceptance: a deliberate change on one machine reads as drift."""
    ok, findings, drift, _ = evaluate_kvm_check(
        registry, baseline, observations, now_hours=0
    )
    return any(setting in line for line in drift.get(device, []))


def example():
    registry = [
        {
            "name": "core-1",
            "kvm_address": "10.0.0.11",
            "interval_hours": 24,
            "last_checked_hours_ago": 30,
        },
        {
            "name": "core-2",
            "kvm_address": "10.0.0.12",
            "interval_hours": 24,
            "last_checked_hours_ago": 30,
        },
        {
            "name": "core-3",
            "kvm_address": "10.0.0.13",
            "interval_hours": 24,
            "last_checked_hours_ago": 2,
        },
    ]
    baseline = {
        "boot_order": "nvme",
        "virtualization": "on",
        "power_recovery": "last-state",
    }
    observations = {
        "core-1": {
            "reachable": True,
            "screenshot_ref": "shots/core-1.png",
            "settings": dict(baseline),
        },
        "core-2": {
            "reachable": True,
            "screenshot_ref": "shots/core-2.png",
            "settings": dict(baseline, boot_order="usb"),
        },
    }
    return registry, baseline, observations


def main():
    registry, baseline, observations = example()
    ok, findings, drift, reapply = evaluate_kvm_check(
        registry, baseline, observations, now_hours=0
    )
    assert ok and not findings, findings
    assert list(drift) == ["core-2"], drift
    assert reapply == {"core-2": {"boot_order": "nvme"}}, reapply
    assert deliberate_change_caught(
        registry, baseline, observations, "core-2", "boot_order"
    )
    print("cluster_kvm_drift_check self-check ok")


if __name__ == "__main__":
    main()
