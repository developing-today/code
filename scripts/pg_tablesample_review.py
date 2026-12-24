#!/usr/bin/env python3
"""PostgreSQL TABLESAMPLE review checker (#25752).

TABLESAMPLE sampling happens *before* WHERE: ``WHERE`` selectivity multiplies
the sampled fraction, it does not refill it. BERNOULLI samples rows
independently; SYSTEM samples whole blocks (cheaper, but rows are correlated
within a block, so estimates skew on clustered data). REPEATABLE(seed) makes
the sample reproducible for regression/QA. This module reviews one query.
"""

from __future__ import annotations

import re

_PATTERN = re.compile(
    r"TABLESAMPLE\s+(BERNOULLI|SYSTEM)\s*\(\s*([0-9]*\.?[0-9]+)\s*\)"
    r"(?:\s+REPEATABLE\s*\(\s*(-?[0-9]*\.?[0-9]+)\s*\))?",
    re.IGNORECASE,
)


def parse(sql):
    """Return list of {method, percent, seed} for each TABLESAMPLE clause."""
    out = []
    for m in _PATTERN.finditer(sql):
        out.append(
            {
                "method": m.group(1).upper(),
                "percent": float(m.group(2)),
                "seed": float(m.group(3)) if m.group(3) is not None else None,
            }
        )
    if "tablesample" in sql.lower() and not out:
        raise ValueError("TABLESAMPLE present but unparseable (custom method?)")
    return out


def expected_rows(table_rows, percent, where_selectivity=1.0):
    """Sampling is pre-WHERE, so the two selectivities multiply."""
    if table_rows < 0:
        raise ValueError("table_rows must be non-negative")
    if not 0 < percent <= 100:
        raise ValueError(f"percent must be in (0, 100], got {percent}")
    if not 0 <= where_selectivity <= 1:
        raise ValueError("where_selectivity must be in [0, 1]")
    return table_rows * (percent / 100.0) * where_selectivity


def review(sql, purpose="adhoc", clustered=False):
    """purpose: 'adhoc' | 'regression' | 'qa'. Returns (severity, msg) list."""
    findings = []
    for clause in parse(sql):
        pct = clause["percent"]
        if not 0 < pct <= 100:
            findings.append(("error", f"TABLESAMPLE percent {pct} outside (0, 100]"))
        if pct == 100:
            findings.append(
                ("warning", "TABLESAMPLE 100% samples everything; drop the clause")
            )
        if purpose in ("regression", "qa") and clause["seed"] is None:
            findings.append(
                (
                    "error",
                    f"{purpose} query without REPEATABLE(seed): sample "
                    "is not reproducible between runs",
                )
            )
        if clause["method"] == "SYSTEM" and clustered:
            findings.append(
                (
                    "warning",
                    "SYSTEM sampling on clustered data: whole blocks "
                    "are correlated, estimates skew; prefer BERNOULLI",
                )
            )
        if re.search(r"\bWHERE\b", sql, re.IGNORECASE):
            findings.append(
                (
                    "info",
                    "TABLESAMPLE is pre-WHERE: effective selectivity "
                    f"is {pct}% of rows times WHERE selectivity, "
                    "not a refilled sample",
                )
            )
    return findings


def _self_check():
    sql = "SELECT * FROM t TABLESAMPLE BERNOULLI (10) REPEATABLE (42) WHERE x > 1"
    assert parse(sql) == [{"method": "BERNOULLI", "percent": 10.0, "seed": 42.0}]
    assert expected_rows(1_000_000, 10, 0.5) == 50_000
    assert [s for s, _ in review(sql, purpose="qa")] == ["info"]
    assert (
        review("SELECT * FROM t TABLESAMPLE SYSTEM (5)", purpose="qa", clustered=True)[
            0
        ][0]
        == "error"
    )
    print("pg_tablesample_review self-check ok")


if __name__ == "__main__":
    _self_check()
