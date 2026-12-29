#!/usr/bin/env python3
"""Conformance witness-age guard (code#26124).

The living conformance record is only living if its witnesses are
fresh. A witnessed row older than the age bound, a witness dated in
the future, a witness with no pinned run, an unwitnessed row that is
not a declared gap, and a declared gap with no expiry are findings.
Waivers cover staleness only while unexpired.
"""

import json
import sys

MAX_WITNESS_AGE_DAYS = 90


def evaluate(rows, today_day, max_age_days=MAX_WITNESS_AGE_DAYS):
    findings = []
    seen = set()
    for row in rows:
        name = row.get("package", "")
        if not name:
            findings.append("unnamed conformance row")
            continue
        if name in seen:
            findings.append(f"{name}: duplicate conformance row")
        seen.add(name)
        witnessed = row.get("witnessed_day")
        gap = bool(row.get("gap"))
        if witnessed is None:
            if not gap:
                findings.append(f"{name}: unwitnessed and not a declared gap")
            elif row.get("gap_expires_day") is None:
                findings.append(f"{name}: declared gap without expiry")
            elif row["gap_expires_day"] < today_day:
                findings.append(f"{name}: declared gap expired")
            continue
        if witnessed > today_day:
            findings.append(f"{name}: witness dated in the future")
        if not row.get("witness_run"):
            findings.append(f"{name}: witness without a pinned run")
        waiver_until = row.get("waiver_until_day")
        waived = waiver_until is not None and waiver_until >= today_day
        if today_day - witnessed > max_age_days and not waived:
            findings.append(f"{name}: witness older than {max_age_days} days")
    return findings


def _self_check():
    good = [
        {
            "package": "id-cards",
            "witnessed_day": 100,
            "witness_run": "51646238130",
            "gap": False,
        }
    ]
    assert evaluate(good, today_day=120) == []
    assert evaluate(good, today_day=300)
    print("conformance_witness_age_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        payload = json.load(sys.stdin)
        print(json.dumps(evaluate(payload["rows"], payload["today_day"])))
