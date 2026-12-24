#!/usr/bin/env python3
"""PostgreSQL generated-columns migration guard (#25082).

``GENERATED ALWAYS AS (...) STORED|VIRTUAL`` columns carry
hard rules a migration linter can check before deploy: the
expression must be immutable, may not use subqueries or
reference another generated column (or itself), the column
may not also carry a DEFAULT or identity, triggers may not
assign to it, and VIRTUAL columns cannot back an index,
primary key, or foreign key (those need STORED).  Pure
decision core; live migration linting stays with the
umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class GeneratedColumn:
    name: str
    kind: str = "stored"           # "stored" | "virtual"
    expression_immutable: bool = True
    uses_subquery: bool = False
    references_generated: bool = False
    references_self: bool = False
    has_default: bool = False
    is_identity: bool = False
    indexed: bool = False
    in_primary_key: bool = False
    in_foreign_key: bool = False
    trigger_assigns: bool = False


def validate(columns) -> list:
    findings = []
    names = set()
    for col in columns:
        if col.name in names:
            findings.append(f"{col.name}: duplicate generated column")
        names.add(col.name)
        if col.kind not in ("stored", "virtual"):
            findings.append(
                f"{col.name}: kind {col.kind!r} is not "
                f"STORED or VIRTUAL")
            continue
        if not col.expression_immutable:
            findings.append(
                f"{col.name}: generation expression must be "
                f"immutable (no volatile/stable functions)")
        if col.uses_subquery:
            findings.append(
                f"{col.name}: generation expression may not "
                f"contain a subquery")
        if col.references_generated:
            findings.append(
                f"{col.name}: generation expression may not "
                f"reference another generated column")
        if col.references_self:
            findings.append(
                f"{col.name}: generation expression may not "
                f"reference itself")
        if col.has_default or col.is_identity:
            findings.append(
                f"{col.name}: a generated column cannot also "
                f"have a DEFAULT or identity")
        if col.trigger_assigns:
            findings.append(
                f"{col.name}: triggers may not assign to a "
                f"generated column")
        if col.kind == "virtual" and (col.indexed
                                      or col.in_primary_key
                                      or col.in_foreign_key):
            findings.append(
                f"{col.name}: VIRTUAL generated columns cannot "
                f"back an index, primary key, or foreign key; "
                f"use STORED")
    return findings


def _self_check() -> None:
    assert validate([GeneratedColumn("total", indexed=True)]) == []
    assert validate([GeneratedColumn("v", kind="virtual",
                                     indexed=True)])
    assert validate([GeneratedColumn("x",
                                     expression_immutable=False)])
    print("pg_generated_columns_guard self-check ok")


if __name__ == "__main__":
    _self_check()
