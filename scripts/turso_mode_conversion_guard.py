#!/usr/bin/env python3
"""Guard for Turso DB mode conversion plans (code#6827).

Empirically (CLI v1.0.33): the `turso db list` TYPE column is the
only mode evidence (SQLite = libsql, Turso = TursoDB); there is no
`turso db rename`; a `--from-db` fork inherits the source type and
can never change mode. The only working libsql->TursoDB conversion
is a full export/import data move: export, copy the export files to
the target basename, import, then verify the target TYPE. A plan
that renames, forks-to-convert, drops the source before the target
verifies, or asserts mode from anything but TYPE is refused.
"""

from __future__ import annotations

REQUIRED_STEPS = ("export", "copy_to_target_basename", "import", "verify_type")


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("mode_evidence") != "db_list_type_column":
        findings.append(
            "mode asserted from something other than the db list TYPE column"
        )
    if record.get("plan") == "rename":
        findings.append("plan relies on turso db rename, which does not exist")
    if record.get("plan") == "fork":
        findings.append("plan forks to change mode; a fork inherits the source type")
    if record.get("plan") == "export_import":
        steps = record.get("steps") or []
        for step in REQUIRED_STEPS:
            if step not in steps:
                findings.append(f"export/import plan missing step {step}")
        if (
            steps
            and "verify_type" in steps
            and steps.index("verify_type") != len(steps) - 1
        ):
            findings.append("verify_type is not the final step")
    elif record.get("plan") not in ("rename", "fork"):
        findings.append(
            f"conversion plan {record.get('plan', '?')!r} is not export_import"
        )
    if record.get("source_dropped_before_verify"):
        findings.append("source dropped before target TYPE verified")
    if (
        record.get("target_type")
        and record.get("desired_type")
        and record["target_type"] != record["desired_type"]
    ):
        findings.append(
            f"target TYPE {record['target_type']} != desired {record['desired_type']}"
        )
    if record.get("claimed_converted") and not record.get("target_type"):
        findings.append("conversion claimed without reading back target TYPE")
    return findings


def _self_check() -> None:
    good = {
        "mode_evidence": "db_list_type_column",
        "plan": "export_import",
        "steps": list(REQUIRED_STEPS),
        "desired_type": "Turso",
        "target_type": "Turso",
        "claimed_converted": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("turso_mode_conversion_guard self-check OK")


if __name__ == "__main__":
    _self_check()
