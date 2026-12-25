#!/usr/bin/env python3
"""NixOS auto-rebuild rollback guard (#18338, lane OS slice).

Post-switch: previous generation retained, critical-service probes run,
any probe failure rolls back to exactly the previous generation and is
reported. Pure record validator.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    if record.get("previous_generation_retained") is not True:
        f.append("previous-generation-not-retained")
    if record.get("rollback_armed") is not True:
        f.append("rollback-not-armed")
    probes = record.get("post_switch_probes")
    if not isinstance(probes, dict) or not probes:
        f.append("post-switch-probes-missing")
        probes = {}
    failed = [k for k, v in probes.items() if v is not True]
    if failed and record.get("rollback_executed") is not True:
        f.append("probe-failed-no-rollback")
    if failed and record.get("failure_reported") is not True:
        f.append("probe-failure-unreported")
    if record.get("rollback_executed") is True and record.get(
        "rollback_target"
    ) != record.get("previous_generation"):
        f.append("rollback-target-not-previous")
    if record.get("outcome") == "switched" and record.get(
        "switch_generation"
    ) == record.get("previous_generation"):
        f.append("switched-to-same-generation")
    if record.get("outcome") not in ("switched", "rolled-back", "deferred"):
        f.append("outcome-unnamed")
    return f


GOOD = {
    "previous_generation_retained": True,
    "rollback_armed": True,
    "post_switch_probes": {
        "queue-broker": True,
        "secrets-broker": True,
        "tailscaled": True,
    },
    "rollback_executed": False,
    "rollback_target": None,
    "failure_reported": True,
    "outcome": "switched",
    "switch_generation": "gen-42",
    "previous_generation": "gen-41",
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("nixos_rebuild_rollback_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
