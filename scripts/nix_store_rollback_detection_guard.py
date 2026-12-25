#!/usr/bin/env python3
"""Nix store rollback / ACL regression detection guard (#12752, lane NW slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for live wiring.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    if (
        record.get("generation_before") is None
        or record.get("generation_after") is None
    ):
        f.append("generation-unknown")
    elif record["generation_after"] < record["generation_before"] and not record.get(
        "rollback_named"
    ):
        f.append("generation-rolled-back-unnamed")
    if record.get("store_paths_missing") and not record.get("missing_named"):
        f.append("store-paths-missing-unnamed")
    if record.get("nixbld_acl_ok") is False and not record.get("acl_repaired"):
        f.append("nixbld-acl-broken-unrepaired")
    if record.get("daemon_restarted") and not record.get("post_restart_probe"):
        f.append("no-post-restart-probe")
    if record.get("probe_age_hours") is not None and record["probe_age_hours"] > 24:
        f.append("probe-stale")
    if record.get("recurrence") and not record.get("recurrence_filed"):
        f.append("recurrence-not-filed")
    return f


GOOD = {
    "generation_before": 10,
    "generation_after": 11,
    "nixbld_acl_ok": True,
    "daemon_restarted": True,
    "post_restart_probe": True,
    "probe_age_hours": 1,
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("nix_store_rollback_detection_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
