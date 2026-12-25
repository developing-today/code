#!/usr/bin/env python3
"""PostgreSQL pg_trgm transaction-scoped threshold pattern (#26501).

Guard + template pairing gin_trgm_ops / gist_trgm_ops indexes with
``SET LOCAL pg_trgm.*_threshold``. The failure mode is GUC leakage:
a session-level ``SET pg_trgm.similarity_threshold`` survives back
into a connection pool and silently changes the next borrower's
similarity semantics. ``SET LOCAL`` inside the transaction (or
``set_config(..., true)``) cannot leak. The guard scans SQL text
(comments and string literals stripped first, so prose mentioning
SET is not flagged) and validates index DDL pairing.

Source supplement: research-supplement-postgresql-pg-trgm-21513-b238-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

THRESHOLD_GUCS = (
    "pg_trgm.similarity_threshold",
    "pg_trgm.word_similarity_threshold",
    "pg_trgm.strict_word_similarity_threshold",
)
# operator -> the threshold GUC that governs it
OPERATOR_GUC = {
    "%": "pg_trgm.similarity_threshold",
    "<%": "pg_trgm.word_similarity_threshold",
    "%>": "pg_trgm.word_similarity_threshold",
    "<<%": "pg_trgm.strict_word_similarity_threshold",
    "%>>": "pg_trgm.strict_word_similarity_threshold",
}
INDEX_OPS = {"gin": "gin_trgm_ops", "gist": "gist_trgm_ops"}


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str


def _strip_noise(sql: str) -> str:
    """Blank out -- and /* */ comments and '...' string literals
    (with '' escaping) so keyword scans see only executable SQL."""
    out: list[str] = []
    i, n = 0, len(sql)
    while i < n:
        if sql.startswith("--", i):
            j = sql.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif sql.startswith("/*", i):
            j = sql.find("*/", i + 2)
            j = n if j < 0 else j + 2
            out.append(" " * (j - i))
            i = j
        elif sql[i] == "'":
            j = i + 1
            while j < n:
                if sql[j] == "'":
                    if j + 1 < n and sql[j + 1] == "'":
                        j += 2
                        continue
                    j += 1
                    break
                j += 1
            out.append("''" + " " * max(0, j - i - 2))
            i = j
        else:
            out.append(sql[i])
            i += 1
    return "".join(out)


_SET_RE = re.compile(
    r"\bSET\s+(LOCAL\s+|SESSION\s+)?(pg_trgm\.\w+_threshold)\b"
    r"\s*(?:=|TO)\s*([0-9]*\.?[0-9]+)?",
    re.IGNORECASE,
)
# set_config's GUC name lives in a string literal, which _strip_noise
# blanks; match it on the raw text separately.
_SET_CONFIG_RAW_RE = re.compile(
    r"\bset_config\s*\(\s*'(pg_trgm\.\w+_threshold)'\s*,"
    r"\s*'([0-9]*\.?[0-9]+)'\s*,\s*(true|false)\s*\)",
    re.IGNORECASE,
)
_ALTER_SET_RE = re.compile(
    r"\bALTER\s+(?:DATABASE|ROLE|USER)\b[^;]*\bSET\s+"
    r"(pg_trgm\.\w+_threshold)\b",
    re.IGNORECASE,
)
_INDEX_RE = re.compile(
    r"\bCREATE\s+(UNIQUE\s+)?INDEX\s+(CONCURRENTLY\s+)?"
    r"(?:IF\s+NOT\s+EXISTS\s+)?[\w\".]+\s+ON\s+[\w\".]+\s+"
    r"USING\s+(gin|gist)\s*\(([^)]*)\)",
    re.IGNORECASE,
)


def _check_threshold_value(guc: str, raw: str | None, findings: list[Finding]) -> None:
    if raw is None:
        return
    value = float(raw)
    if not 0.0 <= value <= 1.0:
        findings.append(
            Finding("error", "threshold-out-of-range", f"{guc}={raw} is outside [0, 1]")
        )
    elif value == 0.0:
        findings.append(
            Finding(
                "warning",
                "threshold-zero",
                f"{guc}=0 matches every row with any trigram overlap",
            )
        )


def validate_sql(sql: str, *, indexes: list[dict] | None = None) -> list[Finding]:
    """Lint SQL text. ``indexes`` optionally describes existing
    indexes as {column, method, opclass} for operator coverage."""
    findings: list[Finding] = []
    clean = _strip_noise(sql)
    in_transaction = bool(re.search(r"\bBEGIN\b", clean, re.IGNORECASE))
    for match in _ALTER_SET_RE.finditer(clean):
        findings.append(
            Finding(
                "warning",
                "alter-set-threshold",
                f"ALTER ... SET {match.group(1)} pins the threshold for "
                "every session; prefer SET LOCAL per transaction",
            )
        )
    for match in _SET_RE.finditer(clean):
        scope, guc, value = match.group(1), match.group(2).lower(), match.group(3)
        if guc not in THRESHOLD_GUCS:
            findings.append(
                Finding(
                    "error",
                    "unknown-threshold-guc",
                    f"{guc} is not a pg_trgm threshold GUC",
                )
            )
            continue
        if scope is None or scope.strip().upper() == "SESSION":
            findings.append(
                Finding(
                    "error",
                    "session-set-threshold",
                    f"SET {guc} is session-scoped and leaks through "
                    "connection pools; use SET LOCAL inside the "
                    "transaction",
                )
            )
        elif not in_transaction:
            findings.append(
                Finding(
                    "error",
                    "set-local-outside-transaction",
                    f"SET LOCAL {guc} outside a transaction block has "
                    "no effect (PostgreSQL warns and discards it)",
                )
            )
        _check_threshold_value(guc, value, findings)
    for match in _SET_CONFIG_RAW_RE.finditer(sql):
        guc, value, is_local = (
            match.group(1).lower(),
            match.group(2),
            match.group(3).lower() == "true",
        )
        if not is_local:
            findings.append(
                Finding(
                    "error",
                    "set-config-session-threshold",
                    f"set_config('{guc}', ..., false) is session-scoped "
                    "and leaks through connection pools; pass true "
                    "(transaction-local)",
                )
            )
        elif not in_transaction:
            findings.append(
                Finding(
                    "error",
                    "set-local-outside-transaction",
                    f"set_config('{guc}', ..., true) outside a "
                    "transaction block has no lasting effect",
                )
            )
        _check_threshold_value(guc, value, findings)
    for match in _INDEX_RE.finditer(clean):
        concurrently = bool(match.group(2))
        method, columns = match.group(3).lower(), match.group(4)
        for opclass in re.findall(
            r"\b(gin_trgm_ops|gist_trgm_ops)\b", columns, re.IGNORECASE
        ):
            if opclass.lower() != INDEX_OPS[method]:
                findings.append(
                    Finding(
                        "error",
                        "trgm-opclass-method-mismatch",
                        f"USING {method} with {opclass.lower()} cannot "
                        f"build; {method} needs {INDEX_OPS[method]}",
                    )
                )
        if concurrently and in_transaction:
            findings.append(
                Finding(
                    "error",
                    "concurrent-index-in-transaction",
                    "CREATE INDEX CONCURRENTLY cannot run inside a transaction block",
                )
            )
    if indexes is not None:
        covered = {
            str(ix.get("column", "")).lower()
            for ix in indexes
            if str(ix.get("opclass", "")).lower() in INDEX_OPS.values()
        }
        for operator in ("<<%", "%>>", "<%", "%>", "%"):
            # Word-boundary-ish operator scan on stripped SQL; the
            # longer operators are checked first and blanked so a
            # bare % inside <% is not double-counted.
            if operator in clean:
                clean = clean.replace(operator, " ")
                if not covered:
                    findings.append(
                        Finding(
                            "warning",
                            "similarity-without-trgm-index",
                            f"operator {operator} "
                            f"({OPERATOR_GUC[operator]}) with no "
                            "gin_trgm_ops/gist_trgm_ops index: sequential "
                            "scan",
                        )
                    )
    return findings


def similarity_query(
    table: str,
    column: str,
    *,
    guc: str = "pg_trgm.word_similarity_threshold",
    operator: str = "<%",
) -> str:
    """The transaction-scoped template: threshold bound as a
    parameter ($1), probe text as $2; nothing interpolated."""
    if guc not in THRESHOLD_GUCS:
        raise ValueError(f"unknown threshold GUC {guc!r}")
    if OPERATOR_GUC.get(operator) != guc:
        raise ValueError(
            f"operator {operator!r} is governed by "
            f"{OPERATOR_GUC.get(operator)}, not {guc}"
        )
    for ident in (table, column):
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", ident):
            raise ValueError(f"unsafe identifier {ident!r}")
    return (
        "BEGIN;\n"
        f"SET LOCAL {guc} = $1;\n"
        f"SELECT * FROM {table} WHERE {column} {operator} $2;\n"
        "COMMIT;\n"
    )


def index_ddl(table: str, column: str, *, method: str = "gin") -> str:
    if method not in INDEX_OPS:
        raise ValueError(f"method must be gin or gist, got {method!r}")
    for ident in (table, column):
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", ident):
            raise ValueError(f"unsafe identifier {ident!r}")
    return (
        f"CREATE INDEX CONCURRENTLY {table}_{column}_trgm_idx "
        f"ON {table} USING {method} ({column} {INDEX_OPS[method]});"
    )


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]
