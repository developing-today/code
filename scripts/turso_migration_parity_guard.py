#!/usr/bin/env python3
"""Guard for #6581: Supabase -> Turso cutover parity discipline.

Distinct from the wave-classification slice: per migrated table, row
count and checksum parity, dual-read diff clean before cutover, RLS
policies translated (never silently dropped), writes fenced or
replayed during cutover, rollback rehearsed, and no table left on
Supabase without a named reason after the wave.
"""

from __future__ import annotations


def check(record: dict) -> list[str]:
    findings: list[str] = []
    for table in record.get("tables", []):
        name = table.get("name")
        if table.get("source_rows") != table.get("target_rows"):
            findings.append(f"{name} row-count parity mismatch")
        if not table.get("checksum_match"):
            findings.append(f"{name} checksum parity not verified")
        if table.get("cut_over") and not table.get("dual_read_diff_clean"):
            findings.append(f"{name} cut over without clean dual-read diff")
        if table.get("rls_policies") and not table.get("rls_translated"):
            findings.append(f"{name} RLS policies not translated")
        if table.get("cut_over") and not (
            table.get("writes_fenced") or table.get("writes_replayed")
        ):
            findings.append(f"{name} cut over with unfenced, unreplayed writes")
    if record.get("tables") and not record.get("rollback_rehearsed"):
        findings.append("rollback never rehearsed")
    for leftover in record.get("left_on_supabase", []):
        if not leftover.get("reason"):
            findings.append(f"{leftover.get('name')} left on Supabase unnamed")
    if record.get("source_dropped_before_soak"):
        findings.append("source dropped before soak completed")
    return findings


def _self_check() -> None:
    ok = {
        "tables": [
            {
                "name": "public.notes",
                "source_rows": 5,
                "target_rows": 5,
                "checksum_match": True,
                "cut_over": True,
                "dual_read_diff_clean": True,
                "rls_policies": True,
                "rls_translated": True,
                "writes_fenced": True,
            }
        ],
        "rollback_rehearsed": True,
        "left_on_supabase": [{"name": "agent.tasks", "reason": "keep-postgres"}],
    }
    assert check(ok) == [], check(ok)
    print("turso_migration_parity_guard self-check ok")


if __name__ == "__main__":
    _self_check()
