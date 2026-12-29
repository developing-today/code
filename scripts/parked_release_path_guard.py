#!/usr/bin/env python3
"""Parked-task release-path guard (#16006, lane OK slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for the live remainder.
"""

import sys

BROKER_CONDITIONS = ("task_terminal", "task_status", "event_seen")


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    paths = record.get("release_paths")
    if not isinstance(paths, dict):
        f.append("release-paths-missing")
        paths = {}
    for cond in BROKER_CONDITIONS:
        if paths.get(cond) not in ("revalidator-enabled", "wake", "manual-named"):
            f.append(f"no-release-path-{cond}")
    if paths.get("person_answer") != "wake":
        f.append("person-answer-not-wake-owned")
    if record.get("revalidator_mode") not in ("enabled", "observe-only-with-expiry"):
        f.append("revalidator-observe-only-indefinite")
    if (
        record.get("default_pick_excludes_conditioned_parks") is True
        and record.get("revalidator_mode") != "enabled"
    ):
        f.append("excluded-parks-without-automatic-release")
    if record.get("satisfied_park_oracle") is not True:
        f.append("satisfied-park-release-oracle-missing")
    if record.get("would_release_age_bounded") is not True:
        f.append("would-release-records-unbounded")
    return f


GOOD = {
    "release_paths": {
        "task_terminal": "revalidator-enabled",
        "task_status": "revalidator-enabled",
        "event_seen": "revalidator-enabled",
        "person_answer": "wake",
    },
    "revalidator_mode": "enabled",
    "default_pick_excludes_conditioned_parks": True,
    "satisfied_park_oracle": True,
    "would_release_age_bounded": True,
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("parked_release_path_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
