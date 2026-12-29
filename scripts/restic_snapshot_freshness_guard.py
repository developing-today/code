#!/usr/bin/env python3
"""Restic snapshot freshness / retention guard (#19725).

Repeated OpenCode DB R2 restic-check failures were investigated;
earlier slices guarded check diagnostics. This guard names the
snapshot side: latest snapshot older than its bound (or age
unknown), snapshot taken by the wrong host or missing an expected
path, no keep policy so forget/prune can eat history, a stale
repository check, and prune running while the last check failed.
"""


def evaluate(snap):
    findings = []
    age = snap.get("latest_snapshot_age_hours")
    bound = snap.get("max_snapshot_age_hours") or 48
    if age is None:
        findings.append("snapshot-age-unknown")
    elif age > bound:
        findings.append("snapshot-stale")
    host = snap.get("snapshot_host")
    expected_host = snap.get("expected_host")
    if expected_host and host != expected_host:
        findings.append("snapshot-host-mismatch")
    paths = snap.get("snapshot_paths") or []
    for want in snap.get("expected_paths") or []:
        if want not in paths:
            findings.append("snapshot-path-missing")
            break
    keep = snap.get("keep_policy") or {}
    if not any(
        keep.get(k) for k in ("keep_daily", "keep_weekly", "keep_monthly", "keep_last")
    ):
        findings.append("keep-policy-missing")
    check_age = snap.get("check_age_hours")
    check_bound = snap.get("max_check_age_hours") or 24 * 7
    if check_age is None:
        findings.append("check-age-unknown")
    elif check_age > check_bound:
        findings.append("check-stale")
    if snap.get("prune_ran") and snap.get("last_check_ok") is False:
        findings.append("prune-after-failed-check")
    return findings


def _self_check():
    ok = {
        "latest_snapshot_age_hours": 5,
        "max_snapshot_age_hours": 48,
        "snapshot_host": "amd-6",
        "expected_host": "amd-6",
        "snapshot_paths": ["/db"],
        "expected_paths": ["/db"],
        "keep_policy": {"keep_daily": 7},
        "check_age_hours": 24,
        "last_check_ok": True,
    }
    assert evaluate(ok) == []
    assert "snapshot-stale" in evaluate(dict(ok, latest_snapshot_age_hours=100))
    print("restic_snapshot_freshness_guard self-check OK")


if __name__ == "__main__":
    _self_check()
