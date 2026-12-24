#!/usr/bin/env python3
"""Guard core for #16096: durable metadata store schema migration safety.

Names: a store with no schema version, a reader refusing the prior version
(breaking rolling deploy), a migration with no backup or rollback path, a
downgrade attempt, and an unknown future version silently accepted instead
of refused.
"""

from __future__ import annotations


def evaluate(store: dict, reader_version: int) -> list[str]:
    findings: list[str] = []
    version = store.get("schema_version")
    if version is None:
        findings.append("metadata store carries no schema_version")
        return findings
    if version > reader_version and not store.get("future_version_refused"):
        findings.append(
            f"store schema v{version} newer than reader v{reader_version} not refused"
        )
    if version < reader_version:
        if not store.get("migration_backup"):
            findings.append(f"migration v{version}->v{reader_version} has no backup")
        if not store.get("migration_rollback"):
            findings.append(
                f"migration v{version}->v{reader_version} has no rollback path"
            )
    if store.get("downgrade_attempted"):
        findings.append("metadata store downgrade attempted")
    if not store.get("prior_version_readable", True):
        findings.append(
            "reader cannot read prior schema version (rolling deploy breaks)"
        )
    return findings


def self_check() -> None:
    assert evaluate({"schema_version": 3}, 3) == []
    assert evaluate({}, 3)
    print("metadata_store_migration_guard self-check OK")


if __name__ == "__main__":
    self_check()
