#!/usr/bin/env python3
"""Offline pg_checksums verification guardrail (#27058).

pg_checksums operates on a stopped cluster only: --check, --enable and
--disable against a running server are refused by the tool, and
automation that does not model that either fails noisily or, worse,
skips verification silently. This planner validates an offline
checksum-verification step for stopped standbys and restored backups,
including the pg_verifybackup pairing for restored backups.
"""

import sys

MODES = ("check", "enable", "disable")
SYNC_METHODS = ("syncfs", "fsync")


def plan_step(
    mode,
    *,
    server_running,
    data_dir,
    sync_method=None,
    no_sync=False,
    source="standby",
    verifybackup=False,
):
    """Validate one pg_checksums step; return (argv, findings).

    source is "standby" (stopped replica) or "restored-backup".
    """
    findings = []
    if mode not in MODES:
        return None, [f"unknown mode {mode!r}: expected one of {MODES}"]
    if server_running:
        findings.append(
            "pg_checksums is offline-only: the server must be stopped "
            "before --check/--enable/--disable"
        )
    if not data_dir:
        findings.append("no data directory (-D) given")
    if sync_method is not None:
        if sync_method not in SYNC_METHODS:
            findings.append(f"unknown --sync-method {sync_method!r}")
        if mode == "check":
            findings.append(
                "--sync-method applies to --enable/--disable only; "
                "--check writes nothing"
            )
    if no_sync and mode == "check":
        findings.append("--no-sync is meaningless with --check")
    if no_sync and mode in ("enable", "disable"):
        findings.append(
            "--no-sync skips the final sync: a crash can leave the "
            "checksum state inconsistent with the control file"
        )
    if source == "restored-backup" and mode == "check" and not verifybackup:
        findings.append(
            "restored backups must pair pg_checksums --check with "
            "pg_verifybackup (manifest) verification"
        )
    if source not in ("standby", "restored-backup"):
        findings.append(f"unknown source {source!r}")
    if findings:
        return None, findings
    argv = ["pg_checksums", f"--{mode}", "-D", data_dir]
    if sync_method:
        argv.append(f"--sync-method={sync_method}")
    if no_sync:
        argv.append("--no-sync")
    return argv, []


def standby_automation_plan(*, data_dir, checksums_enabled):
    """Ordered offline steps for a stopped standby: verify if enabled,
    otherwise enable with syncfs then verify."""
    steps = []
    if not checksums_enabled:
        argv, findings = plan_step(
            "enable", server_running=False, data_dir=data_dir, sync_method="syncfs"
        )
        assert not findings, findings
        steps.append(argv)
    argv, findings = plan_step("check", server_running=False, data_dir=data_dir)
    assert not findings, findings
    steps.append(argv)
    return steps


def main():
    argv, findings = plan_step(
        "enable",
        server_running=False,
        data_dir="/var/lib/pg/data",
        sync_method="syncfs",
    )
    assert findings == [] and "--sync-method=syncfs" in argv
    _, findings = plan_step("check", server_running=True, data_dir="/var/lib/pg/data")
    assert any("offline-only" in f for f in findings)
    assert (
        len(
            standby_automation_plan(
                data_dir="/var/lib/pg/data", checksums_enabled=False
            )
        )
        == 2
    )
    print("pg_checksums_guard: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
