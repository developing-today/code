#!/usr/bin/env python3
"""PostgreSQL 18 contrib/pg_overexplain EXPLAIN options (#26557).

Evaluates the DEBUG and RANGE_TABLE instrumentation options: when each
is safe to enable (interactive debugging session on a replica or a
quiet primary), when it is not (production preload, hot OLTP path,
untrusted SQL -- DEBUG output exposes internal planner state), and
validates a worked example's plan output actually contains the
sections the option promises.  No production configuration is changed
by this evaluation.  Related: #26574 (runbook), #26535.  Refs #21513.
"""

from __future__ import annotations

import sys

OPTIONS = {
    "DEBUG": {
        "adds": ["Disabled Nodes", "Parallel Safe", "extParam",
                 "allParam"],
        "safe_when": ["interactive session", "replica",
                      "quiet primary"],
        "unsafe_when": ["shared_preload_libraries",
                        "hot OLTP path", "untrusted SQL"],
    },
    "RANGE_TABLE": {
        "adds": ["Range Table"],
        "safe_when": ["interactive session", "replica",
                      "quiet primary"],
        "unsafe_when": ["shared_preload_libraries",
                        "hot OLTP path", "untrusted SQL"],
    },
}

WORKED_EXAMPLE = {
    "query": "EXPLAIN (DEBUG) SELECT * FROM t WHERE id = $1;",
    "plan": ("Seq Scan on t\n"
             "  Filter: (id = $1)\n"
             "  Disabled Nodes: Index Scan\n"
             "  Parallel Safe: true\n"
             "  extParam: $1\n"
             "  allParam: $1"),
    "interpretation": "The index path exists but is disabled in this "
                      "session; $1 is an external parameter, so the "
                      "plan is the generic shape for any id value.",
}


def guidance(option, context):
    """Return (allowed, reasons) for enabling `option` in `context`."""
    spec = OPTIONS.get(option.upper())
    if spec is None:
        return False, [f"unknown pg_overexplain option: {option}"]
    reasons = []
    for bad in spec["unsafe_when"]:
        if bad in context:
            reasons.append(f"unsafe: {bad}")
    if reasons:
        return False, reasons
    if not any(good in context for good in spec["safe_when"]):
        return False, ["no recognised safe context; treat as unsafe"]
    return True, ["session-level debugging context"]


def validate_example(option, plan_text):
    """A worked example must show every section the option adds."""
    spec = OPTIONS.get(option.upper())
    if spec is None:
        return {"valid": False,
                "findings": [{"code": "unknown-option",
                              "detail": option}]}
    findings = [{"code": "missing-section", "detail": section}
                for section in spec["adds"] if section not in plan_text]
    return {"valid": not findings, "findings": findings}


def check_version(major):
    """pg_overexplain ships with PostgreSQL 18 contrib."""
    if major < 18:
        return {"valid": False, "findings": [
            {"code": "version-too-old",
             "detail": f"pg_overexplain needs PostgreSQL 18+, got {major}"}]}
    return {"valid": True, "findings": []}


def self_check():
    assert guidance("DEBUG", "interactive session on replica")[0]
    assert not guidance("DEBUG", "shared_preload_libraries")[0]
    assert validate_example("DEBUG", WORKED_EXAMPLE["plan"])["valid"]
    assert check_version(18)["valid"]
    print("pg_overexplain_options self-check ok")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
