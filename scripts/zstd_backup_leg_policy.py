#!/usr/bin/env python3
"""Daily zstd full-copy leg policy for the OpenCode session DB (#14515).

Pure core for the portable fast-restore leg: dated artifact naming,
sha256 manifest verification, keep-daily/weekly/monthly retention
planning, both-targets landing checks, and watchdog marker freshness.
No I/O beyond argument parsing; the live upload leg stays host work.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from datetime import date, timedelta

ARTIFACT_RE = re.compile(r"^opencode-(\d{4})-(\d{2})-(\d{2})\.db\.zst$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
KEEP_DAILY, KEEP_WEEKLY, KEEP_MONTHLY = 7, 4, 12
TARGETS = ("drive", "laptop-archive")


def artifact_name(day: date) -> str:
    return f"opencode-{day.isoformat()}.db.zst"


def parse_artifact(name: str) -> date | None:
    m = ARTIFACT_RE.match(name or "")
    if not m:
        return None
    try:
        return date(int(m[1]), int(m[2]), int(m[3]))
    except ValueError:
        return None


@dataclass(frozen=True)
class Copy:
    target: str
    name: str
    sha256: str
    size_bytes: int


def verify_copy(copy: Copy, manifest_sha256: str) -> list[str]:
    """Findings for one landed copy; empty means verified."""
    findings = []
    if copy.target not in TARGETS:
        findings.append(f"unknown target {copy.target!r}")
    if parse_artifact(copy.name) is None:
        findings.append(f"undated or malformed artifact name {copy.name!r}")
    if not SHA256_RE.match(copy.sha256 or ""):
        findings.append("copy sha256 is not a lowercase hex digest")
    if not SHA256_RE.match(manifest_sha256 or ""):
        findings.append("manifest sha256 is not a lowercase hex digest")
    elif copy.sha256 != manifest_sha256:
        findings.append("copy sha256 does not match manifest")
    if copy.size_bytes <= 0:
        findings.append("copy is empty")
    return findings


def landing_complete(copies: list[Copy], manifest_sha256: str, day: date) -> list[str]:
    """A day counts landed only when both targets hold the verified copy."""
    findings = []
    by_target = {}
    for copy in copies:
        if parse_artifact(copy.name) != day:
            findings.append(f"{copy.target}: artifact {copy.name!r} is not for {day}")
            continue
        if copy.target in by_target:
            findings.append(f"{copy.target}: duplicate copy for {day}")
        by_target[copy.target] = copy
        findings.extend(
            f"{copy.target}: {f}" for f in verify_copy(copy, manifest_sha256)
        )
    for target in TARGETS:
        if target not in by_target:
            findings.append(f"{target}: missing copy for {day}")
    return findings


def retention_plan(days: list[date], today: date) -> tuple[list[date], list[date]]:
    """(keep, expire) under keep-daily 7 / keep-weekly 4 / keep-monthly 12.

    The newest artifact of each of the last 7 days, each of the last 4
    ISO weeks, and each of the last 12 calendar months is kept. Future
    dated artifacts are never expired by the planner (clock skew is a
    finding for a human, not a deletion reason).
    """
    uniq = sorted(set(days))
    keep: set[date] = set()
    daily = [d for d in uniq if today - timedelta(days=KEEP_DAILY - 1) <= d <= today]
    keep.update(daily)
    for back in range(KEEP_WEEKLY):
        anchor = today - timedelta(weeks=back)
        week = [
            d
            for d in uniq
            if d.isocalendar()[:2] == anchor.isocalendar()[:2] and d <= today
        ]
        if week:
            keep.add(max(week))
    for back in range(KEEP_MONTHLY):
        year, month = today.year, today.month - back
        while month <= 0:
            month += 12
            year -= 1
        month_days = [
            d for d in uniq if (d.year, d.month) == (year, month) and d <= today
        ]
        if month_days:
            keep.add(max(month_days))
    keep.update(d for d in uniq if d > today)
    return sorted(keep), [d for d in uniq if d not in keep]


def watchdog_finding(last_success: date | None, today: date) -> str | None:
    if last_success is None:
        return "zstd leg has no success marker"
    if last_success > today:
        return "zstd leg success marker is future-dated"
    if today - last_success > timedelta(days=1):
        return f"zstd leg stale: last success {last_success}, today {today}"
    return None


def main() -> int:
    today = date(2026, 12, 24)
    assert parse_artifact(artifact_name(today)) == today
    assert parse_artifact("opencode.db.zst") is None
    digest = "a" * 64
    copies = [Copy(t, artifact_name(today), digest, 5_000_000_000) for t in TARGETS]
    assert landing_complete(copies, digest, today) == []
    assert landing_complete(copies[:1], digest, today)
    keep, expire = retention_plan(
        [today - timedelta(days=n) for n in range(400)], today
    )
    assert (
        today in keep
        and expire
        and len(keep) <= KEEP_DAILY + KEEP_WEEKLY + KEEP_MONTHLY
    )
    assert watchdog_finding(today, today) is None
    assert watchdog_finding(None, today)
    print("zstd_backup_leg_policy self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
