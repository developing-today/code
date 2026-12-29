#!/usr/bin/env python3
"""Guard pm-console merge freshness: fresh heartbeat must not mask stale code (#13126)."""


def evaluate(s, max_age_s=3600):
    f = []
    if (
        s.get("host_version") != s.get("main_version")
        and s.get("version_age_s", 0) > max_age_s
    ):
        f.append("console serving stale main beyond age bound")
    if s.get("host_seen_fresh") and s.get("host_version") != s.get("main_version"):
        f.append("fresh hostSeen masks stale deployed version")
    if s.get("local_unpushed_commits", 0) > 0:
        f.append("local unpushed commits block fast-forward sync")
    if s.get("detached_head"):
        f.append("primary checkout on detached HEAD")
    if s.get("sync_failures", 0) >= 3 and not s.get("alerted"):
        f.append("repeated sync failures without alert")
    if s.get("synced") and not s.get("redeployed_after_sync"):
        f.append("checkout synced but console not redeployed")
    if s.get("preserved_branch_required") and not s.get("preserved_branch"):
        f.append("unpushed work not preserved on a parked branch")
    return f


def self_check():
    assert (
        evaluate(
            {
                "host_version": "a",
                "main_version": "a",
                "synced": True,
                "redeployed_after_sync": True,
            }
        )
        == []
    )
    return True


if __name__ == "__main__":
    self_check()
    print("pm_console_merge_freshness_guard self-check ok")
