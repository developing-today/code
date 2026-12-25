#!/usr/bin/env python3
"""Quota producer staleness guard (#12200).

The meta quota producer failing as "unknown" conflated three states:
object missing, sample stale, and sample from the future (clock skew).
Each is a distinct finding; a fresh well-formed sample is the only ok.
"""

MAX_AGE_S = 3600


def evaluate(*, present, age_s, weekly_pct):
    findings = []
    if not present:
        return ["subscription-quota-missing: producer wrote no quota object"]
    if age_s is None:
        findings.append("sample-age-unknown: no timestamp on quota sample")
    elif age_s < 0:
        findings.append(
            f"sample-from-future: age {age_s}s indicates clock skew, not freshness"
        )
    elif age_s > MAX_AGE_S:
        findings.append(
            f"sample-stale: age {age_s}s > {MAX_AGE_S}s; producer may be dead"
        )
    if weekly_pct is None:
        findings.append(
            "weekly-pct-missing: quota object without a percentage is not a reading"
        )
    elif not 0 <= weekly_pct <= 100:
        findings.append(f"weekly-pct-out-of-range: {weekly_pct}")
    return findings


def _self_check():
    assert evaluate(present=True, age_s=60, weekly_pct=42) == []
    assert evaluate(present=False, age_s=None, weekly_pct=None)
    print("quota_producer_staleness_guard self-check ok")


if __name__ == "__main__":
    _self_check()
