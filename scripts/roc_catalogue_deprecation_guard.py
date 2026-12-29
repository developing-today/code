#!/usr/bin/env python3
"""Deprecation guard for the Roc app-library catalogue (#26105).

Catalogue rows with consumer examples (earlier slices) must not keep
recommending dead packages: a deprecated row needs a replacement that
exists and is not itself deprecated, plus a sunset day; past sunset
it must no longer be recommended. Pure stdlib; days are integer
epoch-days supplied by the caller (no wall clock).
"""

from __future__ import annotations


def check_catalogue(rows, now_day):
    """rows: [{package, status, replacement?, sunset_day?,
    recommended?}]. Returns sorted findings."""
    findings = []
    by_name = {}
    for row in rows:
        name = row.get("package") or "<unnamed>"
        if name in by_name:
            findings.append(f"duplicate-package:{name}")
        by_name[name] = row
    for row in rows:
        name = row.get("package") or "<unnamed>"
        status = row.get("status")
        if status not in ("active", "deprecated"):
            findings.append(f"unknown-status:{name}:{status}")
            continue
        sunset = row.get("sunset_day")
        if status == "active":
            if sunset is not None:
                findings.append(f"sunset-on-active:{name}")
            continue
        replacement = row.get("replacement")
        if not replacement:
            findings.append(f"deprecated-without-replacement:{name}")
        elif replacement == name:
            findings.append(f"self-replacement:{name}")
        elif replacement not in by_name:
            findings.append(f"replacement-missing:{name}:{replacement}")
        elif by_name[replacement].get("status") == "deprecated":
            findings.append(f"replacement-deprecated:{name}:{replacement}")
        if not isinstance(sunset, int):
            findings.append(f"deprecated-without-sunset:{name}")
        elif now_day > sunset and row.get("recommended"):
            findings.append(f"sunset-passed-still-recommended:{name}")
        if row.get("recommended") and isinstance(sunset, int) and now_day <= sunset:
            findings.append(f"deprecated-still-recommended:{name}")
    return sorted(findings)


def _self_check():
    rows = [
        {"package": "id-rng", "status": "active"},
        {
            "package": "old-rng",
            "status": "deprecated",
            "replacement": "id-rng",
            "sunset_day": 200,
        },
    ]
    assert check_catalogue(rows, 100) == []
    bad = [dict(rows[1], replacement=None)]
    assert "deprecated-without-replacement:old-rng" in check_catalogue(bad, 100)
    late = rows[:1] + [dict(rows[1], recommended=True)]
    assert "sunset-passed-still-recommended:old-rng" in check_catalogue(late, 300)
    print("roc_catalogue_deprecation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
