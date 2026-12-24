#!/usr/bin/env python3
"""Guard against pm-console serving stale code behind a fresh heartbeat
(code#13126).

The console stayed up and reported fresh hostSeen while hostVersion
froze: pm-git-sync could not fast-forward past a local unpushed commit,
so redeploy had nothing new. A fresh heartbeat must never read as
healthy when the served version lags main; the sync blockers (local
unpushed commit, detached HEAD, repeated ff failures) are named
findings, not silent retries. Malformed counts fail closed.
"""

FRESH_SEEN_S = 300
SYNC_FAILURE_ESCALATE = 3


def _valid_count(value):
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def evaluate(state):
    """Keys: host_seen_age_s, host_version, main_head, commits_behind,
    sync_failures, detached_head, local_unpushed_commits."""
    findings = []
    age = state.get("host_seen_age_s")
    behind = state.get("commits_behind")
    failures = state.get("sync_failures")
    unpushed = state.get("local_unpushed_commits")
    if not all(_valid_count(v) for v in (age, behind, failures, unpushed)):
        return ["malformed-deploy-state"]
    version = state.get("host_version")
    main = state.get("main_head")
    if not version or not main:
        findings.append("served-version-unknown")
    elif version != main and behind == 0:
        # Version differs but nothing is behind: the checkout diverged,
        # it is not merely lagging.
        findings.append("served-version-diverged-from-main")
    if age <= FRESH_SEEN_S and behind > 0:
        findings.append("stale-serving-fresh-heartbeat")
    elif behind > 0:
        findings.append("deploy-lagging-main")
    if unpushed > 0:
        findings.append("local-unpushed-commit-blocks-fast-forward")
    if state.get("detached_head"):
        findings.append("detached-head-blocks-sync")
    if failures >= SYNC_FAILURE_ESCALATE:
        findings.append("sync-failing-repeatedly")
    return findings


def _self_check():
    base = {
        "host_seen_age_s": 30,
        "host_version": "abc",
        "main_head": "abc",
        "commits_behind": 0,
        "sync_failures": 0,
        "detached_head": False,
        "local_unpushed_commits": 0,
    }
    assert evaluate(base) == []
    assert "stale-serving-fresh-heartbeat" in evaluate(
        {**base, "host_version": "old", "commits_behind": 5}
    )
    print("pm_console_stale_deploy_guard self-check ok")


if __name__ == "__main__":
    _self_check()
