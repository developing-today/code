#!/usr/bin/env python3
"""Planner-debugging runbook using PostgreSQL 18 pg_overexplain (#26574).

Session-level recipes only: ``LOAD 'pg_overexplain'`` in the debugging
session, then ``EXPLAIN (DEBUG)`` / ``EXPLAIN (RANGE_TABLE)``.  The
module renders the runbook and validates a captured session transcript
so a recipe cannot silently rot into a production config change
(``shared_preload_libraries`` / ``ALTER SYSTEM`` are refused) or run
EXPLAIN options before the LOAD that registers them.

Related: #26557 (options documentation).  Refs #21513.
"""

from __future__ import annotations

import re
import sys

RECIPES = {
    "disabled-nodes": {
        "when": "A plan is missing an index/parallel path you expect, or "
                "a node you forced with enable_*=off still appears.",
        "sql": ["LOAD 'pg_overexplain';",
                "EXPLAIN (DEBUG) SELECT ...;"],
        "look_for": ["Disabled Nodes"],
        "interpret": "Disabled Nodes lists paths the planner considered "
                     "but rejected because their node type was disabled; "
                     "if the expected path is absent entirely, the "
                     "problem is statistics/cost, not enable_* settings.",
    },
    "parallel-safety": {
        "when": "A query will not parallelize, or parallelizes when a "
                "function in it should forbid that.",
        "sql": ["LOAD 'pg_overexplain';",
                "EXPLAIN (DEBUG) SELECT ...;"],
        "look_for": ["Parallel Safe"],
        "interpret": "Parallel Safe: false on a node names the subtree "
                     "blocking Gather; trace it to the function/operator "
                     "marked parallel-unsafe rather than raising "
                     "max_parallel_workers_per_gather blindly.",
    },
    "param-ids": {
        "when": "A prepared/generic plan behaves differently from the "
                "custom plan, or a SubPlan/InitPlan parameter is "
                "unexpectedly correlated.",
        "sql": ["LOAD 'pg_overexplain';",
                "EXPLAIN (DEBUG) SELECT ...;"],
        "look_for": ["extParam", "allParam"],
        "interpret": "extParam lists parameters supplied from outside the "
                     "node, allParam every parameter it references; a "
                     "parameter in allParam but not extParam is produced "
                     "inside the subtree (InitPlan), one in both is "
                     "correlated with an outer query level.",
    },
    "range-table": {
        "when": "A view/CTE rewrite surprises you: columns appear, "
                "disappear, or a CTE is inlined/materialized against "
                "expectation.",
        "sql": ["LOAD 'pg_overexplain';",
                "EXPLAIN (RANGE_TABLE) SELECT ... FROM my_view;"],
        "look_for": ["Range Table"],
        "interpret": "The range table shows each RTE after view/CTE "
                     "expansion with its alias and eref columns; compare "
                     "against the view definition to see which rewrite "
                     "step added or dropped a column.",
    },
}

_FORBIDDEN = ("shared_preload_libraries", "alter system",
              "create extension pg_overexplain")


def render_runbook():
    lines = ["# Planner-debugging runbook: pg_overexplain (PostgreSQL 18)",
             "", "Session-level only; never preload in production "
             "configuration. Related: #26557.", ""]
    for name, recipe in RECIPES.items():
        lines += [f"## {name}", "", f"When: {recipe['when']}", "",
                  "```sql", *recipe["sql"], "```", "",
                  "Look for: " + ", ".join(recipe["look_for"]),
                  "", recipe["interpret"], ""]
    return "\n".join(lines)


def validate_session(statements):
    """Check a transcript: LOAD first, session-level only."""
    findings = []
    loaded = False
    for stmt in statements:
        low = stmt.strip().lower()
        if any(bad in low for bad in _FORBIDDEN):
            findings.append({"code": "production-config",
                             "detail": stmt.strip()})
        if low.startswith("load") and "pg_overexplain" in low:
            loaded = True
        if ("explain" in low and ("debug" in low or "range_table" in low)
                and not loaded):
            findings.append({"code": "explain-before-load",
                             "detail": stmt.strip()})
    if not loaded:
        findings.append({"code": "missing-load", "detail": ""})
    return {"valid": not findings, "findings": findings}


def parse_debug_output(plan_text):
    """Extract the DEBUG annotations a recipe tells you to read."""
    out = {"disabled_nodes": [], "parallel_safe": [],
           "ext_param": [], "all_param": []}
    for line in plan_text.splitlines():
        stripped = line.strip()
        m = re.match(r"Disabled Nodes:\s*(.+)", stripped)
        if m:
            out["disabled_nodes"] = [s.strip() for s in
                                     m.group(1).split(",") if s.strip()]
        m = re.match(r"Parallel Safe:\s*(true|false)", stripped)
        if m:
            out["parallel_safe"].append(m.group(1) == "true")
        for key, label in (("ext_param", "extParam"),
                           ("all_param", "allParam")):
            m = re.match(rf"{label}:\s*(.+)", stripped)
            if m:
                out[key] = [s.strip() for s in m.group(1).split()
                            if s.strip()]
    return out


def interpret(parsed):
    notes = []
    if parsed["disabled_nodes"]:
        notes.append("disabled paths present: "
                     + ", ".join(parsed["disabled_nodes"]))
    if parsed["parallel_safe"] and not all(parsed["parallel_safe"]):
        notes.append("a subtree is parallel-unsafe; find its "
                     "function/operator before tuning worker counts")
    correlated = sorted(set(parsed["ext_param"])
                        & set(parsed["all_param"]))
    if correlated:
        notes.append("correlated parameters: " + " ".join(correlated))
    return notes


def self_check():
    book = render_runbook()
    assert "LOAD 'pg_overexplain'" in book
    assert "RANGE_TABLE" in book and "#26557" in book
    ok = validate_session(["LOAD 'pg_overexplain';",
                           "EXPLAIN (DEBUG) SELECT 1;"])
    assert ok["valid"], ok
    print("pg_overexplain_runbook self-check ok")


if __name__ == "__main__":
    if "--runbook" in sys.argv:
        print(render_runbook())
    else:
        self_check()
