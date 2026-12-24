#!/usr/bin/env python3
"""Turso mode-conversion planner (#6827).

There is no rename, no dump, and a --from-db fork inherits the source type
(it can never change mode). The only conversion is a full data move:
export -> copy export to the target basename -> import (named after the
file basename) -> verify TYPE -> repoint producers -> confirm -> delete
old last.
"""
from __future__ import annotations

MODES = {"SQLite": "libsql", "Turso": "tursodb"}
FORBIDDEN = {"rename": "no turso db rename exists",
             "dump": "turso db dump does not exist in this CLI",
             "fork": "a --from-db fork inherits the source type; it cannot change mode"}


def validate_method(method: str) -> str:
    if method in FORBIDDEN:
        raise ValueError(FORBIDDEN[method])
    if method != "export_import":
        raise ValueError(f"unknown conversion method: {method}")
    return method


def import_name(path: str) -> str:
    base = path.rstrip("/").rsplit("/", 1)[-1]
    return base[:-3] if base.endswith(".db") else base


def plan_conversion(source: str, target: str, source_type: str,
                    target_type: str, size_bytes: int = 0,
                    scratch_bytes: int | None = None) -> dict:
    validate_method("export_import")
    if source_type not in MODES or target_type not in MODES:
        raise ValueError("type evidence must be the db list TYPE column: SQLite|Turso")
    if source == target:
        raise ValueError("conversion target must differ from source (no rename)")
    if MODES[source_type] == MODES[target_type]:
        return {"needed": False, "steps": [], "reason": "already in target mode"}
    if scratch_bytes is not None and scratch_bytes < size_bytes:
        raise ValueError("scratch space smaller than the full data move")
    flag = " --tursodb" if target_type == "Turso" else ""
    steps = [f"turso db export {source}",
             f"copy export files to {target}.db (import names the DB after the file basename)",
             f"turso db import {target}.db{flag}",
             f"verify turso db list TYPE for {target} is {target_type}",
             "repoint every producer to the new database",
             "confirm producers healthy on the new database",
             f"delete old database {source} (last, only after confirmation)"]
    assert import_name(f"/scratch/{target}.db") == target
    return {"needed": True, "steps": steps, "data_move_bytes": size_bytes}


def validate_sequence(steps: list[str]) -> list[str]:
    joined = "\n".join(steps).lower()
    findings = []
    order = ["export", "import", "verify", "repoint", "confirm", "delete"]
    positions = [joined.find(k) for k in order]
    if any(p < 0 for p in positions):
        findings.append("missing_required_step")
    elif positions != sorted(positions):
        findings.append("steps_out_of_order_delete_must_be_last")
    return findings


def main() -> int:
    plan = plan_conversion("old", "new", "SQLite", "Turso", 100, 200)
    assert plan["needed"] and not validate_sequence(plan["steps"])
    try:
        validate_method("fork")
    except ValueError:
        pass
    else:
        raise AssertionError("fork conversion must be refused")
    print("turso_mode_conversion_plan: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
