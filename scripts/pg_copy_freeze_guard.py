#!/usr/bin/env python3
"""PostgreSQL COPY ... FREEZE bulk-load safety guard (#25690).

FREEZE is only legal when the target table was created or truncated
in the current subtransaction, and the rows it loads are already
frozen: visible to every snapshot, including ones taken before the
load committed.  That surprises concurrent readers and breaks any
ETL step that expects ordinary MVCC invisibility until commit, so
a plan must state the pre-condition and acknowledge the visibility
caveat explicitly instead of discovering either in production.
"""

from __future__ import annotations

import re


class CopyFreezeError(ValueError):
    pass


def parse_copy(sql):
    """Parse a COPY statement into {table, direction, freeze, options}."""
    if not isinstance(sql, str) or not sql.strip():
        raise CopyFreezeError("COPY statement is empty")
    text = " ".join(sql.strip().rstrip(";").split())
    m = re.match(
        r"(?i)COPY\s+(\"[^\"]+\"|[\w.]+)\s*(?:\([^)]*\))?\s+"
        r"(FROM|TO)\s+(.+)$",
        text,
    )
    if not m:
        raise CopyFreezeError(f"not a COPY statement: {sql!r}")
    table, direction, rest = m.group(1).strip('"'), m.group(2).upper(), m.group(3)
    options = set()
    opt = re.search(r"\(([^()]*)\)\s*$", rest)
    if opt:
        options = {
            o.strip().split()[0].upper() for o in opt.group(1).split(",") if o.strip()
        }
    if re.search(r"(?i)\bFREEZE\b", rest):
        options.add("FREEZE")
    return {
        "table": table,
        "direction": direction,
        "freeze": "FREEZE" in options,
        "options": sorted(options),
    }


def audit_plan(plan):
    """Findings for a bulk-load plan dict; [] means the plan is sound."""
    if not isinstance(plan, dict):
        raise CopyFreezeError("plan must be a dict")
    findings = []
    parsed = parse_copy(plan.get("sql", ""))
    if not parsed["freeze"]:
        return findings  # ordinary COPY: no FREEZE caveats apply
    if parsed["direction"] != "FROM":
        findings.append("FREEZE is only valid for COPY FROM, not COPY TO")
    if not plan.get("created_or_truncated_in_same_subtransaction"):
        findings.append(
            "FREEZE requires the table to be created or truncated in "
            "the same subtransaction as the COPY"
        )
    if plan.get("table_created_in_prior_transaction"):
        findings.append(
            "table created in a prior transaction cannot use FREEZE; "
            "truncate it in this subtransaction or drop FREEZE"
        )
    if not plan.get("snapshot_visibility_acknowledged"):
        findings.append(
            "frozen rows are visible to pre-existing snapshots; the "
            "plan must acknowledge that concurrent readers may see "
            "the load before commit"
        )
    if plan.get("expects_invisible_until_commit"):
        findings.append(
            "plan expects MVCC invisibility until commit, which "
            "FREEZE explicitly does not provide"
        )
    if plan.get("target_is_partitioned"):
        findings.append(
            "FREEZE is not supported for partitioned tables; load "
            "each partition (created/truncated in-subtransaction) "
            "separately"
        )
    if plan.get("concurrent_readers") and not plan.get("readers_notified"):
        findings.append(
            "concurrent readers are present but not notified that "
            "frozen rows appear immediately"
        )
    return findings


def checklist():
    return [
        "create or truncate the target in the same subtransaction",
        "COPY FROM ... (FREEZE) only; never COPY TO",
        "acknowledge frozen rows are visible to old snapshots",
        "notify concurrent readers, or load with no readers",
        "load partitioned targets partition by partition",
    ]


def _self_check():
    good = {
        "sql": "COPY t FROM STDIN (FREEZE)",
        "created_or_truncated_in_same_subtransaction": True,
        "snapshot_visibility_acknowledged": True,
    }
    assert audit_plan(good) == []
    assert audit_plan({"sql": "COPY t TO STDOUT"}) == []
    assert len(checklist()) == 5
    print("pg_copy_freeze_guard self-check ok")


if __name__ == "__main__":
    _self_check()
