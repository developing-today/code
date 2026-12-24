#!/usr/bin/env python3
"""pg_verifybackup CI gate paired with isolated restore drills (#27012).

``pg_verifybackup`` only earns its place as a CI gate when three
conditions hold, and each one fails silently in a hand-rolled job:

* the binary's major version matches the server that produced the
  backup (a mismatched verifier can reject a good backup or, worse,
  wave through a format it does not understand);
* checksums and WAL parsing are actually on -- ``--skip-checksums``
  and ``--no-parse-wal`` turn the gate into a manifest-shaped no-op;
* the paired restore drill is isolated from production and runs a
  smoke query, so "verified" also means "restorable".

This module builds the exact command line, validates a gate
configuration against those rules, and classifies run outcomes.  The
fixture matrix rule is the point of the gate: a valid fixture must
pass and a corrupt fixture must fail; a gate that passes both (or
fails both) demonstrates nothing and is itself a finding.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass, field

_FORMATS = ("plain", "tar")


@dataclass
class GateConfig:
    server_major: int
    verifier_major: int
    backup_format: str = "plain"
    manifest_path: str | None = None  # None = default backup_manifest
    skip_checksums: bool = False
    parse_wal: bool = True
    exit_on_error: bool = True
    wal_directory: str | None = None
    # Restore-drill side of the gate.
    drill_host: str = ""
    production_host: str = ""
    drill_smoke_query: str = ""
    drill_scheduled: bool = True


def build_command(config: GateConfig, backup_dir: str) -> list[str]:
    """The pg_verifybackup argv for a validated configuration."""
    cmd = ["pg_verifybackup"]
    if config.exit_on_error:
        cmd.append("--exit-on-error")
    if config.manifest_path:
        cmd.append(f"--manifest-path={config.manifest_path}")
    if config.wal_directory:
        cmd.append(f"--wal-directory={config.wal_directory}")
    # Deliberately never emitted: --skip-checksums / --no-parse-wal.
    # validate_config() rejects configs that ask for them.
    cmd.append(backup_dir)
    return cmd


def validate_config(config: GateConfig) -> list[str]:
    findings: list[str] = []
    if config.verifier_major != config.server_major:
        findings.append(
            f"pg_verifybackup major {config.verifier_major} does not match "
            f"server major {config.server_major}; the verifier must be "
            "version-matched to the backup"
        )
    if config.backup_format not in _FORMATS:
        findings.append(
            f"backup format {config.backup_format!r} is not one of {_FORMATS}"
        )
    if config.skip_checksums:
        findings.append(
            "--skip-checksums disables manifest checksum verification; "
            "the gate would pass corrupt files"
        )
    if not config.parse_wal:
        findings.append(
            "--no-parse-wal disables WAL parsing; a backup whose WAL is "
            "unreadable would pass the gate"
        )
    if not config.exit_on_error:
        findings.append(
            "pg_verifybackup without --exit-on-error reports every problem "
            "but a CI gate must fail on the first invalid file"
        )
    if not config.drill_scheduled:
        findings.append("no isolated restore drill is paired with the gate")
    else:
        if not config.drill_host:
            findings.append("restore drill has no host; isolation is unproven")
        elif config.production_host and config.drill_host == config.production_host:
            findings.append(
                f"restore drill host {config.drill_host!r} is the production "
                "host; the drill must run in isolation"
            )
        if not config.drill_smoke_query.strip():
            findings.append(
                "restore drill runs no smoke query; a restore that starts "
                "but cannot answer queries would pass"
            )
    return findings


@dataclass
class FixtureOutcome:
    name: str
    corrupt: bool
    exit_code: int
    stderr: str = ""


def classify_outcome(outcome: FixtureOutcome) -> str:
    """'pass' or 'fail' for one pg_verifybackup run."""
    return "pass" if outcome.exit_code == 0 else "fail"


def check_fixture_matrix(outcomes: list[FixtureOutcome]) -> list[str]:
    """Both directions must be demonstrated: valid passes, corrupt fails."""
    findings: list[str] = []
    valid = [o for o in outcomes if not o.corrupt]
    corrupt = [o for o in outcomes if o.corrupt]
    if not valid:
        findings.append("no valid-backup fixture outcome recorded")
    if not corrupt:
        findings.append(
            "no corrupt-backup fixture outcome recorded; a gate that has "
            "never been seen to fail is not evidence"
        )
    for outcome in valid:
        if classify_outcome(outcome) != "pass":
            findings.append(
                f"valid fixture {outcome.name!r} failed verification "
                f"(exit {outcome.exit_code}): {outcome.stderr.strip()[:200]}"
            )
    for outcome in corrupt:
        if classify_outcome(outcome) != "fail":
            findings.append(
                f"corrupt fixture {outcome.name!r} PASSED verification; "
                "the gate does not detect corruption"
            )
    return findings


@dataclass
class GateReport:
    config: GateConfig
    outcomes: list[FixtureOutcome] = field(default_factory=list)


def check_gate(report: GateReport) -> list[str]:
    return validate_config(report.config) + check_fixture_matrix(report.outcomes)


def _self_check() -> int:
    good = GateConfig(
        server_major=17,
        verifier_major=17,
        drill_host="restore-drill.internal",
        production_host="db.internal",
        drill_smoke_query="SELECT count(*) FROM pg_stat_user_tables",
    )
    assert validate_config(good) == []
    assert build_command(good, "/backups/base")[0] == "pg_verifybackup"
    bad = GateConfig(server_major=17, verifier_major=15, skip_checksums=True)
    assert len(validate_config(bad)) >= 2
    print("pg_verifybackup_gate: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
