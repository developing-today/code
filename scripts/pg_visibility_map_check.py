#!/usr/bin/env python3
"""PostgreSQL visibility-map corruption audit helper (#25568).

Generates amcheck queries using ``pg_check_visible`` and
``pg_check_frozen`` for an explicit list of critical relations, and
turns returned corruption rows into an operator finding.  Relation
names are validated as plain (optionally schema-qualified) identifiers
before interpolation, so the generated SQL cannot be turned into an
injection vector by a relation argument.

A non-empty TID set means the visibility map claims tuples are
all-visible/all-frozen when the heap does not agree.  The remediation
named by the issue is ``pg_truncate_visibility_map`` followed by
``VACUUM``; this helper only prints that plan, it never connects to or
mutates a database.
"""

from __future__ import annotations

import re
import sys

IDENTIFIER_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_$]*$")
CHECKS = ("visible", "frozen")


def validate_relation(relation):
    """Return the normalized relation or raise ValueError."""
    if not isinstance(relation, str) or not relation.strip():
        raise ValueError("relation must be a non-empty string")
    parts = relation.strip().split(".")
    if len(parts) > 2 or any(not IDENTIFIER_RE.match(part) for part in parts):
        raise ValueError(
            "relation {!r} must be a plain table or schema.table identifier".format(
                relation
            )
        )
    return ".".join(parts)


def build_audit_sql(relations):
    """Build one read-only audit query for the given relations."""
    normalized = [validate_relation(relation) for relation in relations]
    if not normalized:
        raise ValueError("at least one relation is required")
    selects = []
    for relation in normalized:
        for check in CHECKS:
            selects.append(
                "SELECT '{relation}' AS relation, '{check}' AS check_name, "
                "count(*) AS corrupt_tids, "
                "coalesce(array_agg(tid ORDER BY tid), ARRAY[]::tid[]) AS tids "
                "FROM pg_check_{check}('{relation}'::regclass) AS tid".format(
                    relation=relation, check=check
                )
            )
    return "\nUNION ALL\n".join(selects) + ";"


def remediation_sql(relation):
    """Return the operator remediation plan for one relation."""
    relation = validate_relation(relation)
    return (
        "SELECT pg_truncate_visibility_map('{relation}'::regclass);\n"
        "VACUUM {relation};"
    ).format(relation=relation)


def assess_results(rows):
    """Return findings for audit rows.

    Each row is a mapping with ``relation``, ``check_name`` and
    ``corrupt_tids`` (the count returned by :func:`build_audit_sql`).
    Clean rows produce no finding; any positive count names the
    remediation for that relation once.
    """
    findings = []
    remediated = set()
    for row in rows:
        relation = validate_relation(row["relation"])
        check = row["check_name"]
        if check not in CHECKS:
            raise ValueError("unknown visibility-map check {!r}".format(check))
        count = row["corrupt_tids"]
        if not isinstance(count, int) or isinstance(count, bool) or count < 0:
            raise ValueError("corrupt_tids must be a non-negative integer")
        if count == 0:
            continue
        findings.append(
            "{}: pg_check_{} returned {} corrupt TID(s); visibility map "
            "disagrees with the heap".format(relation, check, count)
        )
        if relation not in remediated:
            remediated.add(relation)
            findings.append(
                "{}: remediation plan:\n{}".format(
                    relation, remediation_sql(relation)
                )
            )
    return findings


def _self_check():
    sql = build_audit_sql(["public.orders", "accounts"])
    assert "pg_check_visible('public.orders'::regclass)" in sql
    assert "pg_check_frozen('accounts'::regclass)" in sql
    assert assess_results(
        [{"relation": "public.orders", "check_name": "visible", "corrupt_tids": 0}]
    ) == []
    findings = assess_results(
        [{"relation": "public.orders", "check_name": "frozen", "corrupt_tids": 2}]
    )
    assert len(findings) == 2
    assert "pg_truncate_visibility_map" in findings[1]
    print("ok: PostgreSQL visibility-map check self-check passed")
    return 0


def main(argv):
    relations = [arg for arg in argv[1:] if not arg.startswith("--")]
    if not relations:
        return _self_check()
    try:
        print(build_audit_sql(relations))
    except ValueError as error:
        print("ERROR: {}".format(error))
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
