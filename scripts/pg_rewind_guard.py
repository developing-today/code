#!/usr/bin/env python3
"""Guard pg_rewind failover resynchronization plans (#26998).

pg_rewind can only resync a former primary onto a new timeline when
divergence is detectable: wal_log_hints=on or data checksums must have
been enabled *before* the divergence, the target server must be stopped
cleanly (or shut down immediately before), source and target must share
a major version, and a --dry-run pass should precede the real rewind so
an operator sees the file list before anything is overwritten.  After
rewind, --write-recovery-conf (or equivalent standby.signal +
primary_conninfo) is what makes the node reattach as a standby instead
of starting as an isolated primary.
"""

import sys


def audit(plan):
    f = []
    cfg = plan.get("config", {})
    if not (cfg.get("wal_log_hints") is True or cfg.get("data_checksums") is True):
        f.append(
            "ERROR: neither wal_log_hints=on nor data checksums: pg_rewind cannot detect diverged blocks"
        )
    if (
        cfg.get("wal_log_hints_enabled_before_divergence") is False
        and cfg.get("data_checksums") is not True
    ):
        f.append(
            "ERROR: wal_log_hints enabled only after divergence does not help pg_rewind"
        )
    if cfg.get("full_page_writes") is False:
        f.append("WARN: full_page_writes=off weakens divergence detection confidence")
    if plan.get("target_running") is True and not plan.get(
        "target_clean_shutdown_first"
    ):
        f.append(
            "ERROR: target server must be stopped (clean shutdown) before pg_rewind"
        )
    src, tgt = plan.get("source_major"), plan.get("target_major")
    if src is not None and tgt is not None and src != tgt:
        f.append(
            f"ERROR: major version mismatch source={src} target={tgt}: pg_rewind requires same major"
        )
    if plan.get("source_is_standby") and not plan.get(
        "source_promoted_or_timeline_advanced"
    ):
        f.append(
            "ERROR: source has not advanced to a new timeline; nothing to rewind onto"
        )
    if not plan.get("dry_run_recorded"):
        f.append("ERROR: no recorded pg_rewind --dry-run before the real rewind")
    if (
        plan.get("dry_run_diverged_files") is not None
        and plan.get("dry_run_diverged_files", 0) < 0
    ):
        f.append("ERROR: dry-run diverged file count is negative")
    if not (
        plan.get("write_recovery_conf")
        or (plan.get("standby_signal") and plan.get("primary_conninfo_set"))
    ):
        f.append(
            "ERROR: no --write-recovery-conf / standby.signal+primary_conninfo: node would restart as isolated primary"
        )
    if plan.get("restore_target_dir") and plan.get("target_dir"):
        f.append(
            "WARN: both --restore-target-dir and --target-dir set; confirm this is not a stale runbook copy"
        )
    if plan.get("no_sync") and not plan.get("crash_risk_accepted"):
        f.append(
            "WARN: --no-sync skips fsync; crash during rewind can corrupt the target"
        )
    if plan.get("fallback") != "basebackup":
        f.append("WARN: no basebackup fallback declared if pg_rewind refuses")
    return f


def _self_check():
    good = {
        "config": {"wal_log_hints": True, "full_page_writes": True},
        "target_running": False,
        "source_major": 17,
        "target_major": 17,
        "dry_run_recorded": True,
        "dry_run_diverged_files": 12,
        "write_recovery_conf": True,
        "fallback": "basebackup",
    }
    assert audit(good) == [], audit(good)
    assert any("wal_log_hints" in x for x in audit({**good, "config": {}}))
    print("pg_rewind_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(__doc__)
