#!/usr/bin/env python3
"""Worker drift-census guard (#18339, lane OS slice).

Daily census compares each non-PM Worker's deployed commit to main;
drift must be filed, manual deploy paths retired, PM Workers excluded.
Pure record validator: validate(record) returns named findings.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    age = record.get("census_age_hours")
    if not isinstance(age, (int, float)) or isinstance(age, bool) or age > 26:
        f.append("census-stale-or-unmeasured")
    workers = record.get("workers")
    if not isinstance(workers, list) or not workers:
        f.append("workers-missing")
        workers = []
    filed = record.get("drift_issues_filed") or []
    seen = set()
    for w in workers:
        if not isinstance(w, dict):
            f.append("worker-not-object")
            continue
        name = w.get("name") or "unnamed"
        if name in seen:
            f.append(f"duplicate-worker-{name}")
        seen.add(name)
        if w.get("scope") == "pm":
            continue
        if not w.get("deployed_commit"):
            f.append(f"deployed-commit-missing-{name}")
        if w.get("reports_commit") is not True:
            f.append(f"commit-unreported-{name}")
        if (
            w.get("deployed_commit")
            and w.get("deployed_commit") != w.get("main_commit")
            and name not in filed
        ):
            f.append(f"drift-unfiled-{name}")
        if w.get("manual_deploy_path") is True:
            f.append(f"manual-deploy-path-{name}")
    return f


GOOD = {
    "census_age_hours": 3,
    "drift_issues_filed": ["beta"],
    "workers": [
        {
            "name": "alpha",
            "scope": "non-pm",
            "deployed_commit": "aaa",
            "main_commit": "aaa",
            "reports_commit": True,
            "manual_deploy_path": False,
        },
        {
            "name": "beta",
            "scope": "non-pm",
            "deployed_commit": "bbb",
            "main_commit": "ccc",
            "reports_commit": True,
            "manual_deploy_path": False,
        },
        {
            "name": "pm-one",
            "scope": "pm",
            "deployed_commit": "old",
            "main_commit": "ccc",
            "reports_commit": False,
            "manual_deploy_path": True,
        },
    ],
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("worker_drift_census_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
