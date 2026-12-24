#!/usr/bin/env python3
"""PM deployment drift guard (code#14059).

A deployed app must follow main: drift past the bound is an alarm, and
/health must surface the deployed commit + its age — a freshness dashboard
must never silently be the stalest thing it reports. Unknown deployed
version is a finding, never assumed current.
"""
from __future__ import annotations

MAX_BEHIND_COMMITS = 50
MAX_AGE_HOURS = 48


def assess(deployed_sha, main_sha, behind_by, deployed_age_hours,
           health_shows_version):
    findings = []
    if not deployed_sha:
        findings.append("deployed version unknown (health exposes no commit)")
    if behind_by is None:
        findings.append("drift unmeasured (compare unavailable)")
    elif behind_by > MAX_BEHIND_COMMITS:
        findings.append(f"deployment {behind_by} commits behind main "
                        f"(bound {MAX_BEHIND_COMMITS})")
    if deployed_age_hours is not None and deployed_age_hours > MAX_AGE_HOURS:
        findings.append(f"deployed build {deployed_age_hours}h old "
                        f"(bound {MAX_AGE_HOURS}h)")
    if not health_shows_version:
        findings.append("/health does not render deployed commit + age")
    if deployed_sha and main_sha and deployed_sha == main_sha and not findings:
        return {"verdict": "current", "findings": []}
    return {"verdict": "drift" if findings else "following",
            "findings": findings}


def _self_check():
    r = assess("7d3dcebe", "main", 4687, 24 * 9, False)
    assert r["verdict"] == "drift" and len(r["findings"]) == 3
    assert assess("abc", "abc", 0, 1, True)["verdict"] == "current"
    print("deploy_drift_guard self-check ok")


if __name__ == "__main__":
    _self_check()
