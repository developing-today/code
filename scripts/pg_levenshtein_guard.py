"""Length-guarded fuzzystrmatch Levenshtein queries (#25940).

PostgreSQL's contrib/fuzzystrmatch ``levenshtein`` /
``levenshtein_less_equal`` raise a runtime error when either input
exceeds 255 characters.  Guard rule (explicit, documented): inputs
over the limit are *rejected* by default; callers may opt into
truncation to 255 characters, never silent.  Candidate rows are
pre-filtered with pg_trgm similarity (the ``%`` operator, GIN/GiST
indexable) before any ``levenshtein_less_equal`` call, so the
guarded path never sequential-scans the full table.
"""

from __future__ import annotations

import re

MAX_LEN = 255
_IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


def guard_input(text: str, *, rule: str = "reject") -> str:
    if len(text) <= MAX_LEN:
        return text
    if rule == "reject":
        raise ValueError(
            f"input of {len(text)} chars exceeds fuzzystrmatch "
            f"{MAX_LEN}-character limit"
        )
    if rule == "truncate":
        return text[:MAX_LEN]
    raise ValueError(f"unknown guard rule: {rule!r}")


def levenshtein_less_equal(a: str, b: str, max_d: int) -> int:
    """Distance if <= max_d, else max_d + 1 (fuzzystrmatch semantics).

    Both inputs are length-guarded first, so the 255/256 boundary is
    an explicit ValueError here rather than a database runtime error.
    """
    if max_d < 0:
        raise ValueError("max_d must be >= 0")
    guard_input(a)
    guard_input(b)
    if abs(len(a) - len(b)) > max_d:
        return max_d + 1
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        row_min = i
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
            row_min = min(row_min, cur[-1])
        if row_min > max_d:
            return max_d + 1
        prev = cur
    dist = prev[-1]
    return dist if dist <= max_d else max_d + 1


def build_query(table: str, column: str) -> str:
    """Guarded fuzzy-search SQL: pg_trgm pre-filter, then distance.

    Parameters: $1 = search text (<= 255 chars, guarded by caller),
    $2 = max distance.  The length predicates keep long-field rows
    out of the fuzzystrmatch call entirely.
    """
    for ident in (table, column):
        if not _IDENT_RE.match(ident):
            raise ValueError(f"invalid identifier: {ident!r}")
    return (
        f"SELECT {column}, levenshtein_less_equal({column}, $1, $2) AS dist "
        f"FROM {table} "
        f"WHERE {column} % $1 "
        f"AND length({column}) <= {MAX_LEN} AND length($1) <= {MAX_LEN} "
        f"AND levenshtein_less_equal({column}, $1, $2) <= $2 "
        f"ORDER BY dist"
    )
