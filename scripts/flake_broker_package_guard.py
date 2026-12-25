#!/usr/bin/env python3
"""Flake broker package guard (#18340, lane PG slice).

Laptop Fleet/brokers must run from the pinned Nix flake package: no
shadow binary, no manual copy, version/rev matching the pin, rollback
generation retained, health verified after switch. Pure validator;
umbrella stays open for live host wiring.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    if not r.get("flake_rev") or r.get("flake_rev") != r.get("pinned_rev"):
        f.append("flake-rev-not-pinned")
    ex = r.get("exec_start", "")
    if not isinstance(ex, str) or not ex.startswith("/nix/store/"):
        f.append("exec-start-not-nix-store")
    if r.get("shadow_binary") is not False:
        f.append("shadow-binary-present")
    if r.get("manual_copy") is not False:
        f.append("manual-binary-copy")
    if not r.get("version") or r.get("version") != r.get("pinned_version"):
        f.append("version-not-pinned")
    if r.get("rollback_generation_retained") is not True:
        f.append("rollback-generation-missing")
    if r.get("health_verified_after_switch") is not True:
        f.append("health-not-verified")
    if r.get("drift_reported") is not True and r.get("drift_present") is True:
        f.append("drift-unreported")
    return f


GOOD = {
    "flake_rev": "abc123",
    "pinned_rev": "abc123",
    "exec_start": "/nix/store/x-fleet/bin/fleet",
    "shadow_binary": False,
    "manual_copy": False,
    "version": "0.1.0",
    "pinned_version": "0.1.0",
    "rollback_generation_retained": True,
    "health_verified_after_switch": True,
    "drift_present": False,
    "drift_reported": True,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("flake_broker_package_guard self-check PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
