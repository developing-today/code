#!/usr/bin/env python3
"""Declarative VM guest definition guard (#5772).

Guests are declarative generations {domain definition, flake-built
disk image, NixOS source rev}; data volumes attach to generations,
never live inside them. The libvirt renderer pick (nixvirt vs
flake-generated XML) is recorded with its reason; microvm.nix is the
presumptive ephemeral/agent class. Mutable carve-outs start empty:
data may drift, OS definition may not, and full drift requires a
named waiver with owner + reason. A guest must be definable,
startable, and rollback-able from flake state alone.
"""

import sys


def check(item):
    findings = []
    if item.get("guest_class") not in ("microvm", "libvirt"):
        findings.append("guest class not microvm/libvirt")
    if item.get("guest_class") == "libvirt" and not item.get("renderer_pick_recorded"):
        findings.append("libvirt renderer pick not recorded with reason")
    gen = item.get("generation") or {}
    for k in ("domain_definition", "disk_image", "source_rev"):
        if not gen.get(k):
            findings.append(f"generation missing {k}")
    if item.get("data_volume_inside_generation"):
        findings.append("data volume lives inside the generation")
    if item.get("os_definition_drift") and not item.get("waiver"):
        findings.append("OS definition drift without waiver")
    waiver = item.get("waiver")
    if waiver and not (waiver.get("owner") and waiver.get("reason")):
        findings.append("waiver missing owner or reason")
    if not item.get("rollback_from_flake_state"):
        findings.append("no rollback from flake state alone")
    if item.get("imperative_guest_state"):
        findings.append("guest state defined imperatively, not in flake")
    return findings


def _self_check():
    good = {
        "guest_class": "microvm",
        "generation": {
            "domain_definition": "prometheus",
            "disk_image": "flake-built",
            "source_rev": "abc123",
        },
        "rollback_from_flake_state": True,
    }
    assert check(good) == [], check(good)
    assert check(dict(good, data_volume_inside_generation=True)) != []
    assert check(dict(good, guest_class="libvirt")) != []
    print("vm_guest_definition_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
