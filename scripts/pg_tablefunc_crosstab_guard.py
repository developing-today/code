#!/usr/bin/env python3
"""PostgreSQL tablefunc crosstab/connectby guard (#25922).

Two-argument crosstab(source_sql, category_sql) preserves NULL
alignment for missing categories; the one-argument form aligns by
position, so a sparse category silently shifts values into the wrong
columns. connectby must carry an explicit max_depth cap, and
normal_rand must not be called with a negative tuple count.
"""
import re
import sys

CALL_RE = re.compile(r"\b(crosstab|connectby|normal_rand)\s*\(", re.IGNORECASE)


def _split_args(text, start):
    """Split a parenthesised argument list starting after '('."""
    args, depth, quote, current = [], 1, None, []
    i = start
    while i < len(text) and depth:
        ch = text[i]
        if quote:
            current.append(ch)
            if ch == quote:
                if text[i + 1:i + 2] == quote:  # escaped quote ''
                    current.append(text[i + 1])
                    i += 1
                else:
                    quote = None
        elif ch in "'\"":
            quote = ch
            current.append(ch)
        elif ch == "(":
            depth += 1
            current.append(ch)
        elif ch == ")":
            depth -= 1
            if depth:
                current.append(ch)
        elif ch == "," and depth == 1:
            args.append("".join(current).strip())
            current = []
        else:
            current.append(ch)
        i += 1
    tail = "".join(current).strip()
    if tail or args:
        args.append(tail)
    return [a for a in args if a != ""]


def _int_literal(arg):
    try:
        return int(arg.strip())
    except (ValueError, AttributeError):
        return None


def audit_sql(text):
    """Findings for one SQL source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty SQL, tablefunc usage unverified"]
    for match in CALL_RE.finditer(text):
        name = match.group(1).lower()
        args = _split_args(text, match.end())
        if name == "crosstab":
            if len(args) < 2:
                findings.append(
                    "crosstab with one argument aligns values by "
                    "position; sparse categories shift columns — use "
                    "crosstab(source_sql, category_sql)")
            elif len(args) > 2:
                findings.append(
                    f"crosstab takes at most 2 arguments, got {len(args)}")
        elif name == "connectby":
            if len(args) < 5:
                findings.append(
                    "connectby without max_depth (5th argument) walks "
                    "unbounded on cyclic data; pass an explicit cap")
            else:
                depth = _int_literal(args[4])
                if depth is not None and depth <= 0:
                    findings.append(
                        f"connectby max_depth={depth} must be positive "
                        "(0 means unlimited in tablefunc)")
        elif name == "normal_rand":
            if len(args) != 3:
                findings.append(
                    f"normal_rand takes 3 arguments, got {len(args)}")
                continue
            stddev = _int_literal(args[1])
            count = _int_literal(args[2])
            if stddev is not None and stddev < 0:
                findings.append(
                    f"normal_rand stddev={stddev} must be non-negative")
            if count is not None and count < 0:
                findings.append(
                    f"normal_rand num_tuples={count} must be "
                    "non-negative")
    return findings


def _self_check():
    good = ("SELECT * FROM crosstab('SELECT 1', 'SELECT 2') "
            "AS t(a int, b int);\n"
            "SELECT * FROM connectby('t','id','pid','ord',10) "
            "AS t(id int, pid int, lvl int);\n")
    assert audit_sql(good) == [], audit_sql(good)
    assert len(audit_sql("SELECT * FROM crosstab('SELECT 1') t(a int);")) == 1
    assert len(audit_sql(
        "SELECT * FROM connectby('t','id','pid') t(id int);")) == 1
    print("pg_tablefunc_crosstab_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
