#!/usr/bin/env python3
"""PostgreSQL btree_gist schema-migration lint (#25954).

Two silent traps around ``btree_gist``:

* ``gist_inet_ops`` / ``gist_cidr_ops`` are the deprecated inet/cidr
  GiST opclasses.  Indexes built on them must be dropped and rebuilt
  on the current opclasses before ``pg_upgrade``; a migration that
  creates new ones (or leaves existing ones unaddressed ahead of an
  upgrade) bakes in a failure that only surfaces at upgrade time.
* Multi-column ``EXCLUDE USING gist`` schedule constraints (the
  classic "no overlapping bookings per room" shape) only work when
  scalar equality columns have a GiST opclass -- that is what
  ``btree_gist`` provides -- and when the range column uses an
  overlap operator.  Missing either piece, the DDL either errors at
  apply time or, worse, is silently weakened by a later edit.

This module lints migration SQL text for both, and validates a
structured description of an exclusion constraint.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass, field

DEPRECATED_OPCLASSES = ("gist_inet_ops", "gist_cidr_ops")
# Replacement guidance named in findings.
REPLACEMENTS = {
    "gist_inet_ops": "inet GiST opclass from btree_gist (drop and rebuild the index)",
    "gist_cidr_ops": "cidr GiST opclass from btree_gist (drop and rebuild the index)",
}
OVERLAP_OPERATORS = ("&&",)
EQUALITY_OPERATORS = ("=",)
# Scalar types whose GiST equality support comes from btree_gist.
BTREE_GIST_SCALAR_TYPES = {
    "int",
    "integer",
    "bigint",
    "smallint",
    "text",
    "varchar",
    "character varying",
    "uuid",
    "date",
    "timestamp",
    "timestamptz",
    "boolean",
    "numeric",
    "float8",
    "double precision",
    "inet",
    "cidr",
}
RANGE_TYPES = {
    "int4range",
    "int8range",
    "numrange",
    "tsrange",
    "tstzrange",
    "daterange",
    "int4multirange",
    "int8multirange",
    "nummultirange",
    "tsmultirange",
    "tstzmultirange",
    "datemultirange",
}


def _strip_comments(sql: str) -> str:
    sql = re.sub(r"--[^\n]*", "", sql)
    sql = re.sub(r"/\*.*?\*/", "", sql, flags=re.S)
    return sql


def lint_migration(sql: str) -> list[str]:
    """Findings for one migration's SQL text (empty = clean)."""
    findings: list[str] = []
    body = _strip_comments(sql)
    lowered = body.lower()
    for opclass in DEPRECATED_OPCLASSES:
        for match in re.finditer(rf"\b{opclass}\b", lowered):
            # A DROP INDEX / DROP ... mentioning the opclass in a
            # comment-like remediation note is fine; creation is not.
            window = lowered[max(0, match.start() - 200) : match.start()]
            if "create" in window or "using gist" in window or "exclude" in window:
                findings.append(
                    f"deprecated opclass {opclass} created in migration; "
                    f"use the {REPLACEMENTS[opclass]} before pg_upgrade"
                )
            else:
                findings.append(
                    f"deprecated opclass {opclass} referenced; confirm the "
                    f"index is dropped/rebuilt before pg_upgrade"
                )
    if "exclude" in lowered and "using gist" in lowered:
        if "btree_gist" not in lowered and "create extension" not in lowered:
            findings.append(
                "EXCLUDE USING gist present but migration never ensures "
                "the btree_gist extension; scalar equality columns have "
                "no GiST opclass without it"
            )
        if "&&" not in body:
            findings.append(
                "EXCLUDE USING gist without an overlap operator (&&); "
                "a schedule constraint must exclude overlapping ranges"
            )
    return findings


@dataclass
class ExcludeElement:
    column: str
    column_type: str
    operator: str


@dataclass
class ExcludeConstraint:
    name: str
    elements: list[ExcludeElement] = field(default_factory=list)
    btree_gist_installed: bool = False
    deferrable: bool = False
    where_clause: str | None = None


def validate_exclude_constraint(constraint: ExcludeConstraint) -> list[str]:
    """Validate a structured EXCLUDE USING gist constraint."""
    findings: list[str] = []
    if not constraint.name:
        findings.append("exclusion constraint must be named for operability")
    elif len(constraint.name.encode()) > 63:
        findings.append("constraint name exceeds the 63-byte identifier limit")
    if len(constraint.elements) < 2:
        findings.append(
            "multi-column schedule constraint needs at least an equality "
            "element and a range-overlap element"
        )
    has_overlap = False
    for element in constraint.elements:
        ctype = element.column_type.lower()
        if element.operator in OVERLAP_OPERATORS:
            has_overlap = True
            if ctype not in RANGE_TYPES:
                findings.append(
                    f"overlap operator && on non-range column "
                    f"{element.column} ({element.column_type})"
                )
        elif element.operator in EQUALITY_OPERATORS:
            if ctype in RANGE_TYPES:
                findings.append(
                    f"equality on range column {element.column} does not "
                    "exclude overlaps; use && for the schedule dimension"
                )
            elif (
                ctype in BTREE_GIST_SCALAR_TYPES and not constraint.btree_gist_installed
            ):
                findings.append(
                    f"scalar equality column {element.column} "
                    f"({element.column_type}) needs btree_gist installed "
                    "for a GiST opclass"
                )
        else:
            findings.append(
                f"unsupported operator {element.operator!r} on "
                f"{element.column} in EXCLUDE USING gist"
            )
    if constraint.elements and not has_overlap:
        findings.append(
            "no overlap (&&) element: constraint cannot exclude double-booking"
        )
    columns = [e.column for e in constraint.elements]
    if len(set(columns)) != len(columns):
        findings.append("duplicate column in exclusion constraint elements")
    return findings


def _self_check() -> int:
    good_sql = """
        CREATE EXTENSION IF NOT EXISTS btree_gist;
        ALTER TABLE bookings ADD CONSTRAINT no_overlap
          EXCLUDE USING gist (room_id WITH =, during WITH &&);
    """
    assert lint_migration(good_sql) == []
    bad_sql = "CREATE INDEX i ON nets USING gist (addr gist_inet_ops);"
    assert lint_migration(bad_sql)
    good = ExcludeConstraint(
        name="no_overlap",
        elements=[
            ExcludeElement("room_id", "bigint", "="),
            ExcludeElement("during", "tstzrange", "&&"),
        ],
        btree_gist_installed=True,
    )
    assert validate_exclude_constraint(good) == []
    bad = ExcludeConstraint(
        name="x",
        elements=[ExcludeElement("room_id", "bigint", "=")],
        btree_gist_installed=False,
    )
    assert len(validate_exclude_constraint(bad)) >= 2
    print("pg_btree_gist_lint: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
