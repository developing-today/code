#!/usr/bin/env python3
"""Guard for #6581: Supabase -> Turso migration wave invariants.

A wave record must show: every table classified exactly once
(keep-postgres / turso / d1-pilot / retire, disjoint); KEEP tables are
never migrated, locked, or bulk-rewritten; D1-pilot tables are excluded
from Turso waves (no split-brain shadows left behind); each migrated table
has parity evidence (count + sum(id), or count + ordered spot-hash) and
content samples; shadow-first (source keeps serving until cutover) with
rollback = point the consumer back; retire drops are archive-then-drop and
listed before execution.
"""

from __future__ import annotations

CLASSES = ("keep", "turso", "d1_pilot", "retire")


def check(record: dict) -> list[str]:
    findings: list[str] = []
    classification = record.get("classification") or {}
    seen: dict[str, str] = {}
    for cls in CLASSES:
        for table in classification.get(cls, []):
            if table in seen:
                findings.append(
                    f"table {table} classified twice: {seen[table]} and {cls}"
                )
            seen[table] = cls
    for table in record.get("wave_tables", []):
        cls = seen.get(table)
        if cls is None:
            findings.append(f"wave table {table} has no classification")
        elif cls == "keep":
            findings.append(f"KEEP table {table} in a migration wave")
        elif cls == "d1_pilot":
            findings.append(f"D1-pilot table {table} in a Turso wave")
    if record.get("keep_tables_locked_or_rewritten"):
        findings.append("KEEP tables locked or bulk-rewritten by migration work")
    for table, evidence in (record.get("parity") or {}).items():
        if not evidence.get("count_match"):
            findings.append(f"{table}: parity count not verified")
        if not (evidence.get("sum_id_match") or evidence.get("spot_hash_match")):
            findings.append(f"{table}: no sum(id)/spot-hash parity evidence")
        if not evidence.get("content_samples"):
            findings.append(f"{table}: no content samples checked")
    for table in record.get("cutover_tables", []):
        if table not in (record.get("parity") or {}):
            findings.append(f"{table} cut over without parity evidence")
    if record.get("cutover_tables") and not record.get("shadow_first"):
        findings.append("cutover without shadow-first serving")
    if record.get("cutover_tables") and not record.get("rollback_point_back"):
        findings.append("cutover without point-back rollback")
    for drop in record.get("retire_drops", []):
        if not drop.get("listed_before_execution"):
            findings.append(f"retire drop {drop.get('table')} not listed first")
        if not drop.get("archived"):
            findings.append(f"retire drop {drop.get('table')} not archived first")
    return findings


def _self_check() -> None:
    ok = {
        "classification": {
            "keep": ["agent.tasks"],
            "turso": ["public.notes"],
            "d1_pilot": ["public.decision_log"],
            "retire": ["mirror_history_x"],
        },
        "wave_tables": ["public.notes"],
        "parity": {
            "public.notes": {
                "count_match": True,
                "sum_id_match": True,
                "content_samples": True,
            }
        },
        "cutover_tables": ["public.notes"],
        "shadow_first": True,
        "rollback_point_back": True,
        "retire_drops": [
            {
                "table": "mirror_history_x",
                "archived": True,
                "listed_before_execution": True,
            }
        ],
    }
    assert check(ok) == [], check(ok)
    print("supabase_turso_wave_guard self-check ok")


if __name__ == "__main__":
    _self_check()
