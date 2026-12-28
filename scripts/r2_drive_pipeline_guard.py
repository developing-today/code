#!/usr/bin/env python3
"""Guard slice for developing-today/code#25912: R2-first Drive-archive data pipeline.

Bounded, offline validation of a record describing the live state;
the umbrella stays open for live wiring. Exit 1 with findings named.
"""

import copy, json, sys

SYSTEMS = {"deploy-ledger", "release-ledger", "flag-audit", "pm-data", "id-data"}


def validate(r):
    f = []
    if r.get("default_sink") != "r2":
        f.append("default sink is not R2")
    if r.get("archive_sink") != "drive":
        f.append("archive sink is not Drive")
    wired = set(r.get("wired_systems") or [])
    for s in sorted(SYSTEMS - wired):
        f.append(f"system not wired: {s}")
    if r.get("direct_to_drive"):
        f.append("direct-to-Drive bypass of R2")
    if not r.get("archive_checksum_verified"):
        f.append("archive not checksum-verified")
    if not r.get("dependency_landed_or_waived"):
        f.append("series item 15 dependency neither landed nor waived")
    if not r.get("retry_and_dead_letter"):
        f.append("no retry/dead-letter on pipeline failure")
    if not r.get("retention_policy"):
        f.append("no retention policy")
    return f


GOOD = {
    "default_sink": "r2",
    "archive_sink": "drive",
    "wired_systems": sorted(SYSTEMS),
    "direct_to_drive": False,
    "archive_checksum_verified": True,
    "dependency_landed_or_waived": True,
    "retry_and_dead_letter": True,
    "retention_policy": "r2 90d, drive cold",
}


def main(argv):
    if not argv or "--self-check" in argv:
        bad = validate({})
        good = validate(copy.deepcopy(GOOD))
        print(json.dumps({"good_findings": good, "empty_findings": len(bad)}))
        return 0 if not good and bad else 1
    rec = json.load(sys.stdin)
    findings = validate(rec)
    for x in findings:
        print(x)
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
