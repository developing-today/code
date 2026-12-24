#!/usr/bin/env python3
"""Worlds library capability/licensing guard (#5955).

Worlds import pure and platform-dependent libraries against the
compile-time capability catalog, within hard ceilings (ticks,
sessions, gas, disk). Requested vs discovered-used capability sets
are both listed; a capability change prompts the admin and is
noticed on reconnect. Ecosystem licensing is MIT / Apache / Blue Oak
/ MPL, classified at upload. Dynamic user functions (V3) carry
per-function gas/timeout budgets and premium gating. Negative tests
(capability denied, ceiling exceeded) are required, not optional.
"""

import sys

LICENSES = {"MIT", "Apache-2.0", "BlueOak-1.0.0", "MPL-2.0"}
CEILINGS = ("ticks", "sessions", "gas", "disk")


def check(item):
    findings = []
    if item.get("stage") not in ("v1", "v2", "v3"):
        findings.append("stage not v1/v2/v3")
    for cap in ("requested_capabilities", "discovered_capabilities"):
        if cap not in item:
            findings.append(f"missing {cap} listing")
    extra = set(item.get("discovered_capabilities") or []) - set(
        item.get("requested_capabilities") or []
    )
    if extra:
        findings.append(f"discovered capabilities exceed requested: {sorted(extra)}")
    for c in CEILINGS:
        if not (item.get("ceilings") or {}).get(c):
            findings.append(f"missing {c} ceiling")
    if item.get("license") not in LICENSES and not item.get("license_classified"):
        findings.append("license outside MIT/Apache/BlueOak/MPL and unclassified")
    if item.get("capability_change") and not item.get("admin_prompted"):
        findings.append("capability change without admin prompt")
    if item.get("stage") == "v3" and not item.get("dynamic_function_budgets"):
        findings.append("v3 dynamic functions without gas/timeout budgets")
    if not item.get("negative_tests"):
        findings.append("no negative tests (denied capability / ceiling)")
    return findings


def _self_check():
    good = {
        "stage": "v2",
        "requested_capabilities": ["net"],
        "discovered_capabilities": ["net"],
        "ceilings": {c: 1 for c in CEILINGS},
        "license": "MIT",
        "negative_tests": True,
    }
    assert check(good) == [], check(good)
    assert check(dict(good, discovered_capabilities=["net", "fs"])) != []
    assert check(dict(good, license="GPL-3.0")) != []
    print("worlds_library_capability_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
