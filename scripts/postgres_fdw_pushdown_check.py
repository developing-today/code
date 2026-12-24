#!/usr/bin/env python3
"""postgres_fdw pushdown & async_capable verification guide (#26512).

Executable form of the checklist: parse ``EXPLAIN VERBOSE`` output for
Foreign Scan nodes and their Remote SQL, decide whether quals/joins
actually pushed down (a local Filter above a Foreign Scan means they
did not), and validate the fetch_size / batch_size / async_capable
option set for partitioned foreign tables.  Refs #21513.
"""

from __future__ import annotations

import re
import sys

GUIDE = """\
postgres_fdw verification checklist (#26512):
1. EXPLAIN (VERBOSE) the query; every Foreign Scan should show
   Remote SQL containing the quals and target list you expect.
2. A Filter node above a Foreign Scan means that qual did NOT push
   down -- check operator/function shippability and collations.
3. fetch_size bounds rows per round trip (default 100); raise it for
   bulk scans, lower it for wide rows / tight memory.
4. batch_size > 1 only helps INSERT ... ON CONFLICT-free bulk loads;
   it is ignored when a BEFORE ROW trigger or RETURNING is present.
5. async_capable on partitioned foreign tables lets append children
   fetch concurrently; it requires every child to be async-capable
   and is pointless (and refused here) on a single foreign table.
"""


def parse_explain(plan_text):
    """Foreign scans with remote SQL, plus local filters above them."""
    scans, local_filters = [], []
    current = None
    for line in plan_text.splitlines():
        stripped = line.strip()
        if "Foreign Scan" in stripped:
            current = {"node": stripped, "remote_sql": None}
            scans.append(current)
        elif stripped.startswith("Remote SQL:") and current is not None:
            current["remote_sql"] = stripped[len("Remote SQL:"):].strip()
        elif stripped.startswith("Filter:"):
            local_filters.append(stripped[len("Filter:"):].strip())
            current = None
    return {"foreign_scans": scans, "local_filters": local_filters}


def pushdown_report(plan_text, expected_quals=()):
    parsed = parse_explain(plan_text)
    findings = []
    if not parsed["foreign_scans"]:
        findings.append({"code": "no-foreign-scan",
                         "detail": "plan has no Foreign Scan node"})
    for scan in parsed["foreign_scans"]:
        if not scan["remote_sql"]:
            findings.append({"code": "missing-remote-sql",
                             "detail": scan["node"]})
    remote = " ".join(s["remote_sql"] or ""
                      for s in parsed["foreign_scans"])
    for qual in expected_quals:
        if qual not in remote:
            findings.append({"code": "qual-not-pushed",
                             "detail": qual})
    for filt in parsed["local_filters"]:
        findings.append({"code": "local-filter",
                         "detail": f"Filter above scan did not push "
                                   f"down: {filt}"})
    return {"valid": not findings, "findings": findings,
            "parsed": parsed}


def validate_options(options, *, partitioned=False, children=1,
                     has_returning=False, has_before_row_trigger=False):
    findings = []
    fetch = options.get("fetch_size", 100)
    if not isinstance(fetch, int) or fetch < 1:
        findings.append({"code": "bad-fetch-size",
                         "detail": f"fetch_size={fetch!r}"})
    batch = options.get("batch_size", 1)
    if not isinstance(batch, int) or batch < 1:
        findings.append({"code": "bad-batch-size",
                         "detail": f"batch_size={batch!r}"})
    elif batch > 1 and (has_returning or has_before_row_trigger):
        findings.append({"code": "batch-size-ignored",
                         "detail": "batch_size is ignored with "
                                   "RETURNING or BEFORE ROW triggers"})
    if options.get("async_capable"):
        if not partitioned or children < 2:
            findings.append({"code": "async-without-partition",
                             "detail": "async_capable needs a "
                                       "partitioned foreign table "
                                       "with >=2 children"})
    return {"valid": not findings, "findings": findings}


def self_check():
    plan = ("Foreign Scan on ft\n"
            "  Remote SQL: SELECT id FROM t WHERE id > 10")
    assert pushdown_report(plan, ["id > 10"])["valid"]
    assert validate_options({"fetch_size": 500, "async_capable": True},
                            partitioned=True, children=4)["valid"]
    print("postgres_fdw_pushdown_check self-check ok")


if __name__ == "__main__":
    if "--guide" in sys.argv:
        print(GUIDE)
    else:
        self_check()
