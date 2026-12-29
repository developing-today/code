#!/usr/bin/env python3
"""PostgreSQL DDL migration lint (#25587).

Unguarded ALTER/DROP/TRUNCATE take AccessExclusiveLock and queue
every later statement behind them; an explicit SET LOCAL
lock_timeout bounds that starvation. CREATE INDEX on production
tables must be CONCURRENTLY -- and CONCURRENTLY cannot run inside
a transaction block, so the two rules interact.
"""

import re

_LOCKING_DDL = re.compile(
    r"^\s*(ALTER\s+TABLE|DROP\s+TABLE|TRUNCATE(?:\s+TABLE)?)\b", re.I
)
_CREATE_INDEX = re.compile(
    r"^\s*CREATE\s+(UNIQUE\s+)?INDEX\s+(CONCURRENTLY\s+)?"
    r"(?:IF\s+NOT\s+EXISTS\s+)?[\w.\"]*\s+ON\s+(?:ONLY\s+)?"
    r"(?P<table>[\w.\"]+)",
    re.I,
)
_DROP_INDEX = re.compile(r"^\s*DROP\s+INDEX\s+(CONCURRENTLY\s+)?", re.I)
_LOCK_TIMEOUT = re.compile(
    r"SET\s+(?:LOCAL\s+)?lock_timeout\s*(?:=|TO)\s*'?(\d+)", re.I
)


def split_statements(sql):
    """Naive split on semicolons outside single-quoted strings."""
    stmts, buf, in_str = [], [], False
    for ch in sql or "":
        if ch == "'":
            in_str = not in_str
        if ch == ";" and not in_str:
            stmts.append("".join(buf))
            buf = []
        else:
            buf.append(ch)
    if "".join(buf).strip():
        stmts.append("".join(buf))
    return [s.strip() for s in stmts if s.strip()]


def lint_migration(sql, production_tables=None):
    """production_tables=None means every table counts as production."""
    findings = []

    def add(rule, message):
        findings.append({"rule": rule, "message": message})

    prod = (
        None
        if production_tables is None
        else {t.lower().strip('"') for t in production_tables}
    )
    lock_timeout_seen = False
    in_txn = False
    for stmt in split_statements(sql):
        head = re.sub(r"--[^\n]*", "", stmt).strip()
        if re.match(r"(BEGIN|START\s+TRANSACTION)\b", head, re.I):
            in_txn = True
            lock_timeout_seen = False
            continue
        if re.match(r"(COMMIT|ROLLBACK|END)\b", head, re.I):
            in_txn = False
            lock_timeout_seen = False
            continue
        m = _LOCK_TIMEOUT.search(head)
        if m:
            if int(m.group(1)) == 0:
                add(
                    "lock-timeout-zero",
                    "lock_timeout = 0 waits forever; set a bound so "
                    "DDL cannot starve the lock queue",
                )
            else:
                lock_timeout_seen = True
            continue
        if _LOCKING_DDL.match(head) and not lock_timeout_seen:
            add(
                "ddl-without-lock-timeout",
                "%s without a preceding SET LOCAL lock_timeout; "
                "AccessExclusiveLock will queue all later statements"
                % head.split("(")[0].strip()[:60],
            )
        ci = _CREATE_INDEX.match(head)
        if ci:
            table = ci.group("table").strip('"')
            concurrently = bool(ci.group(2))
            if concurrently and in_txn:
                add(
                    "concurrent-index-in-transaction",
                    "CREATE INDEX CONCURRENTLY on %s inside a "
                    "transaction block always errors; run it outside "
                    "BEGIN/COMMIT" % table,
                )
            elif not concurrently and (prod is None or table.lower() in prod):
                add(
                    "non-concurrent-index",
                    "CREATE INDEX on production table %s without "
                    "CONCURRENTLY blocks writes for the build" % table,
                )
        di = _DROP_INDEX.match(head)
        if di and di.group(1) and in_txn:
            add(
                "concurrent-index-in-transaction",
                "DROP INDEX CONCURRENTLY inside a transaction block always errors",
            )
    return findings


def main():
    good = (
        "BEGIN; SET LOCAL lock_timeout = '2s'; "
        "ALTER TABLE users ADD COLUMN nick TEXT; COMMIT; "
        "CREATE INDEX CONCURRENTLY idx ON users (nick);"
    )
    assert lint_migration(good) == []
    bad = "ALTER TABLE users ADD COLUMN nick TEXT;"
    assert [f["rule"] for f in lint_migration(bad)] == ["ddl-without-lock-timeout"]
    print("pg_ddl_migration_lint: ok")


if __name__ == "__main__":
    main()
