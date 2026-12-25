#!/usr/bin/env python3
"""Observability/backup/recovery drill gate for the lab cluster (#1090).

Pure offline validation: dashboards live, etcd/config snapshots encrypted
and offsite, a Postgres restore drill that actually restored (fresh,
verified), SMART watch armed, and a power-return boot order that is a
valid dependency sequence. Live drills stay with the umbrella.
"""

import sys

MAX_DRILL_AGE_DAYS = 35


def boot_order(deps):
    """Topological order of {service: [dependencies]}; ValueError on cycle
    or unknown dependency. Deterministic (name-sorted within a level)."""
    remaining = {k: set(v) for k, v in deps.items()}
    for svc, ds in remaining.items():
        unknown = ds - set(deps)
        if unknown:
            raise ValueError(f"{svc}: unknown dependencies {sorted(unknown)}")
    order = []
    while remaining:
        ready = sorted(s for s, ds in remaining.items() if not ds)
        if not ready:
            raise ValueError(f"dependency cycle among {sorted(remaining)}")
        order.extend(ready)
        for s in ready:
            del remaining[s]
        for ds in remaining.values():
            ds.difference_update(ready)
    return order


def validate_record(record):
    """Return findings; empty means the recovery record satisfies #1090."""
    findings = []
    if not isinstance(record, dict):
        return ["record must be a mapping"]
    if record.get("dashboards_live") is not True:
        findings.append("dashboards must be live")
    snap = record.get("snapshot") or {}
    if snap.get("encrypted") is not True:
        findings.append("etcd/config snapshots must be encrypted")
    if snap.get("offsite") is not True:
        findings.append("snapshots must be offsite (survive the basement)")
    drill = record.get("restore_drill") or {}
    if drill.get("passed") is not True:
        findings.append("a full restore drill must have passed")
    rows = drill.get("verified_rows")
    if not isinstance(rows, int) or isinstance(rows, bool) or rows <= 0:
        findings.append("restore drill must verify restored data (rows > 0)")
    age = drill.get("age_days")
    if not isinstance(age, (int, float)) or isinstance(age, bool) or age < 0:
        findings.append("restore drill age must be recorded")
    elif age > MAX_DRILL_AGE_DAYS:
        findings.append(f"restore drill stale: {age}d > {MAX_DRILL_AGE_DAYS}d")
    smart = record.get("smart_watch") or {}
    if smart.get("enabled") is not True:
        findings.append("SMART drive-health watch must be enabled")
    deps = record.get("boot_deps")
    if not isinstance(deps, dict) or not deps:
        findings.append("power-return boot dependencies must be recorded")
    else:
        try:
            boot_order(deps)
        except ValueError as exc:
            findings.append(f"power-return boot order invalid: {exc}")
    if record.get("power_return_exercised") is not True:
        findings.append("power-return procedure must be exercised once")
    return findings


def demo_record():
    return {
        "dashboards_live": True,
        "snapshot": {"encrypted": True, "offsite": True},
        "restore_drill": {"passed": True, "verified_rows": 1204, "age_days": 6},
        "smart_watch": {"enabled": True},
        "boot_deps": {
            "network": [],
            "storage": ["network"],
            "postgres": ["storage"],
            "apps": ["postgres"],
        },
        "power_return_exercised": True,
    }


def main(argv):
    if argv == ["--self-check"]:
        assert validate_record(demo_record()) == []
        assert boot_order(demo_record()["boot_deps"])[0] == "network"
        print("cluster_backup_drill self-check ok")
        return 0
    print(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
