#!/usr/bin/env python3
"""DEFERRABLE unique constraint vs ON CONFLICT lint (#25669).

PostgreSQL refuses a DEFERRABLE unique constraint as an
INSERT ... ON CONFLICT arbiter: inference requires a non-deferrable
unique index.  A migration that marks the constraint deferrable
(usually to allow in-transaction swaps) silently breaks every
upsert naming it, discovered only at runtime.  Lint migrations for
the combination, and for deferrable constraints with no stated
reason.
"""

from __future__ import annotations

import re


class DeferrableLintError(ValueError):
    pass


def _norm(sql):
    return " ".join(sql.split())


def find_unique_constraints(sql):
    """[{table, columns, deferrable, name}] from DDL text."""
    if not isinstance(sql, str):
        raise DeferrableLintError("SQL text required")
    text = _norm(sql)
    out = []
    for m in re.finditer(
        r"(?i)(?:CONSTRAINT\s+(\w+)\s+)?UNIQUE\s*(?:NULLS\s+"
        r"(?:NOT\s+)?DISTINCT\s*)?\(([^)]+)\)"
        r"(\s+DEFERRABLE(?:\s+INITIALLY\s+(?:DEFERRED|IMMEDIATE))?)?",
        text,
    ):
        out.append(
            {
                "name": m.group(1),
                "columns": [c.strip() for c in m.group(2).split(",")],
                "deferrable": bool(m.group(3)),
            }
        )
    for m in re.finditer(
        r"(?i)CREATE\s+UNIQUE\s+INDEX\s+(?:IF\s+NOT\s+EXISTS\s+)?"
        r"(\w+)\s+ON\s+[\w.]+\s*\(([^)]+)\)",
        text,
    ):
        out.append(
            {
                "name": m.group(1),
                "columns": [c.strip() for c in m.group(2).split(",")],
                "deferrable": False,
            }
        )
    return out


def find_on_conflict_targets(sql):
    """Column lists named as ON CONFLICT arbiters."""
    text = _norm(sql)
    return [
        [c.strip() for c in m.group(1).split(",")]
        for m in re.finditer(r"(?i)ON\s+CONFLICT\s*\(([^)]+)\)", text)
    ]


def audit_migration(sql, reason=None):
    findings = []
    constraints = find_unique_constraints(sql)
    targets = find_on_conflict_targets(sql)
    for c in constraints:
        if not c["deferrable"]:
            continue
        if c["columns"] in targets:
            findings.append(
                f"DEFERRABLE unique ({', '.join(c['columns'])}) is "
                "named as an ON CONFLICT arbiter; PostgreSQL "
                "requires a non-deferrable unique index for "
                "inference"
            )
        if not reason:
            findings.append(
                f"DEFERRABLE unique ({', '.join(c['columns'])}) has "
                "no stated reason; deferrability should be a "
                "deliberate swap/reorder decision"
            )
    if re.search(r"(?i)ON\s+CONFLICT\s+ON\s+CONSTRAINT", sql or ""):
        for c in constraints:
            if (
                c["deferrable"]
                and c["name"]
                and re.search(
                    r"(?i)ON\s+CONSTRAINT\s+" + re.escape(c["name"]) + r"\b", sql
                )
            ):
                findings.append(
                    f"ON CONFLICT ON CONSTRAINT {c['name']} names a "
                    "DEFERRABLE constraint; not a valid arbiter"
                )
    return findings


def _self_check():
    ok = (
        "CREATE UNIQUE INDEX u ON t (email); "
        "INSERT INTO t VALUES (1) ON CONFLICT (email) DO NOTHING;"
    )
    assert audit_migration(ok) == []
    print("pg_deferrable_unique_lint self-check ok")


if __name__ == "__main__":
    _self_check()
