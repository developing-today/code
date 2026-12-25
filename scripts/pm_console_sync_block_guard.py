#!/usr/bin/env python3
"""pm-console sync-block guard (#13126).

pm-console stopped taking merges because a local unpushed commit in
the primary checkout made every ff-only pull fail while hostSeen
stayed fresh. Core rules: primary checkout carries no unpushed
local commits, sync failure age escalates instead of repeating
silently, fresh hostSeen with stale deployed version is named as
stale-deploy (not healthy), and redeploy runs only after a
successful fast-forward. Pure core; live wiring stays umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_SYNC_FAILURE_MIN = 30


@dataclass(frozen=True)
class SyncBlock:
    host: str
    unpushed_local_commits: int = 0
    sync_failing: bool = False
    sync_failure_age_min: int = 0
    failure_escalated: bool = False
    host_seen_fresh: bool = False
    deployed_version_stale: bool = False
    stale_named: bool = False
    redeploy_after_ff_only: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for s in items:
        if s.host in seen:
            f.append(f"{s.host}: duplicate host")
        seen.add(s.host)
        if s.unpushed_local_commits > 0:
            f.append(
                f"{s.host}: primary checkout has {s.unpushed_local_commits} unpushed local commit(s) blocking ff-only pull"
            )
        if (
            s.sync_failing
            and s.sync_failure_age_min > MAX_SYNC_FAILURE_MIN
            and not s.failure_escalated
        ):
            f.append(
                f"{s.host}: sync failing {s.sync_failure_age_min}min without escalation"
            )
        if s.host_seen_fresh and s.deployed_version_stale and not s.stale_named:
            f.append(
                f"{s.host}: fresh hostSeen with stale deployed version must be named stale-deploy, not healthy"
            )
        if not s.redeploy_after_ff_only:
            f.append(f"{s.host}: redeploy must run only after successful fast-forward")
    return f


def _sound():
    return SyncBlock("amd", 0, False, 0, False, True, False, False, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([SyncBlock("amd", 1)])
    print("pm_console_sync_block_guard self-check OK")


if __name__ == "__main__":
    _self_check()
