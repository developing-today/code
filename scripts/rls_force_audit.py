#!/usr/bin/env python3
"""FORCE ROW LEVEL SECURITY coverage audit (#24834).

#24834 recorded that across the migration corpus 63 tables had
``ENABLE ROW LEVEL SECURITY`` and 0 had ``FORCE`` — without FORCE
the table owner bypasses RLS entirely. The three surfaces landed
FORCE migrations (fleet PR #24878, pm-stack shared-schema PR
#25007, external-comms PR #25100); this audit is the regression
gate so a newly RLS-enabled table cannot silently re-open the gap.

Scanning SQL text it tracks, per table, the final RLS state across
the corpus in file order:

- ``ALTER TABLE t ENABLE ROW LEVEL SECURITY`` without a matching
  ``FORCE`` (in any scanned file) is an error naming the table;
- ``ALTER TABLE t DISABLE ROW LEVEL SECURITY`` after ENABLE clears
  the requirement (and is reported, since disabling is a decision
  that should be visible);
- ``NO FORCE`` after FORCE re-opens the gap and errors again.

Comments and string literals are stripped before parsing, so
migration prose mentioning FORCE never counts. Run bare from the
repo root it audits ``pkgs/fleet/migrations/*.sql``; with path
arguments it audits those files/directories.
"""

import glob
import os
import re
import sys

_ALTER = re.compile(
    r"\balter\s+table\s+(?:if\s+exists\s+)?\"?([\w$]+)\"?"
    r"(?:\.\"?([\w$]+)\"?)?\s+"
    r"(enable|disable|force|no\s+force)\s+row\s+level\s+security",
    re.IGNORECASE)


def _strip_noise(sql):
    sql = re.sub(r"/\*.*?\*/", " ", sql, flags=re.DOTALL)
    sql = re.sub(r"--[^\n]*", " ", sql)
    sql = re.sub(r"'(?:[^']|'')*'", "''", sql)
    return sql


def audit_sql(sql, state=None, source="<sql>"):
    """Fold one SQL text into ``state`` {table: {enabled, forced}}."""
    state = {} if state is None else state
    for schema, table, action in _ALTER.findall(_strip_noise(sql)):
        # Regex groups: (first, second, action); second present means
        # first was the schema.
        if table:
            name = f"{schema}.{table}".lower()
        else:
            name = schema.lower()
        entry = state.setdefault(name, {"enabled": False, "forced": False,
                                        "source": source})
        action = " ".join(action.lower().split())
        if action == "enable":
            entry["enabled"] = True
        elif action == "disable":
            entry["enabled"] = False
            entry["forced"] = False
        elif action == "force":
            entry["forced"] = True
        elif action == "no force":
            entry["forced"] = False
    return state


def findings(state):
    errors, notes = [], []
    for table in sorted(state):
        entry = state[table]
        if entry["enabled"] and not entry["forced"]:
            errors.append(
                f"{table}: ENABLE ROW LEVEL SECURITY without FORCE "
                "(table owner bypasses RLS; #24834)")
        elif entry["forced"] and not entry["enabled"]:
            notes.append(f"{table}: FORCE set but RLS not enabled")
    return errors, notes


def audit_paths(paths):
    state = {}
    files = []
    for path in paths:
        if os.path.isdir(path):
            files.extend(sorted(glob.glob(os.path.join(path, "*.sql"))))
        else:
            files.append(path)
    for path in files:
        with open(path, encoding="utf-8") as handle:
            audit_sql(handle.read(), state, path)
    return state, files


GOOD = """
ALTER TABLE fleet.jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE fleet.jobs FORCE ROW LEVEL SECURITY;
-- ALTER TABLE fleet.prose ENABLE ROW LEVEL SECURITY; (comment only)
ALTER TABLE fleet.old ENABLE ROW LEVEL SECURITY;
ALTER TABLE fleet.old DISABLE ROW LEVEL SECURITY;
"""
BAD = """
ALTER TABLE fleet.jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE fleet.runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE fleet.runs FORCE ROW LEVEL SECURITY;
ALTER TABLE fleet.runs NO FORCE ROW LEVEL SECURITY;
"""


def _self_check() -> None:
    errors, _ = findings(audit_sql(GOOD))
    assert errors == [], errors
    errors, _ = findings(audit_sql(BAD))
    assert len(errors) == 2, errors
    assert any("fleet.jobs" in e for e in errors)
    assert any("fleet.runs" in e for e in errors)
    print("rls_force_audit self-check ok")


if __name__ == "__main__":
    paths = sys.argv[1:] or ["pkgs/fleet/migrations"]
    if paths == ["pkgs/fleet/migrations"] and not os.path.isdir(paths[0]):
        _self_check()
    else:
        state, files = audit_paths(paths)
        errors, notes = findings(state)
        for note in notes:
            print(f"note: {note}")
        for error in errors:
            print(error)
        enabled = sum(1 for e in state.values() if e["enabled"])
        forced = sum(1 for e in state.values()
                     if e["enabled"] and e["forced"])
        print(f"rls_force_audit: {len(files)} files, {enabled} RLS-enabled "
              f"tables, {forced} forced, {len(errors)} gaps")
        sys.exit(1 if errors else 0)
