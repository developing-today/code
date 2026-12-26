#!/usr/bin/env python3
"""Distributed-SQL schema/client lint (#25591).

Two CockroachDB-style hazards:
  * monotonic SERIAL/identity primary keys on high-write,
    range-partitioned tables hotspot writes on the trailing
    Range's leaseholder -- use UUIDs or hash-sharded keys;
  * client transaction wrappers that do not retry SQLSTATE
    40001 (serialization_failure) surface spurious aborts --
    retries must exist and be bounded with backoff.
"""

import re

_MONOTONIC = re.compile(
    r"\b(SERIAL|BIGSERIAL|SMALLSERIAL|GENERATED\s+(?:ALWAYS|BY\s+DEFAULT)"
    r"\s+AS\s+IDENTITY|nextval\s*\()",
    re.I,
)
_CREATE_TABLE = re.compile(
    r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?"
    r"(?P<name>[\w.\"]+)\s*\((?P<body>.*?)\)\s*(?P<tail>[^;]*)",
    re.I | re.S,
)
_PRIMARY_KEY = re.compile(r"PRIMARY\s+KEY", re.I)


def _finding(rule, message):
    return {"rule": rule, "message": message}


def lint_schema(sql, high_write_tables=()):
    findings = []
    high_write = {t.lower().strip('"') for t in high_write_tables}
    for m in _CREATE_TABLE.finditer(sql or ""):
        name = m.group("name").strip('"')
        body, tail = m.group("body"), m.group("tail") or ""
        if not _PRIMARY_KEY.search(body + tail):
            continue
        # The monotonic column itself must be (part of) the PK; a
        # SERIAL sequence column beside a UUID PK does not hotspot.
        columns = [c.strip() for c in body.split(",")]
        pk_cols = set()
        m_pk = re.search(r"PRIMARY\s+KEY\s*\(([^)]*)\)", body + ")", re.I)
        if m_pk:
            pk_cols = {c.strip().strip('"').lower() for c in m_pk.group(1).split(",")}
        monotonic_pk = False
        for col in columns:
            if not _MONOTONIC.search(col):
                continue
            col_name = col.split()[0].strip('"').lower() if col.split() else ""
            if _PRIMARY_KEY.search(col) or col_name in pk_cols:
                monotonic_pk = True
        if not monotonic_pk:
            continue
        partitioned = bool(re.search(r"PARTITION\s+BY\s+RANGE", tail, re.I))
        if partitioned or name.lower() in high_write:
            findings.append(
                _finding(
                    "monotonic-pk-hotspot",
                    "table %s: monotonic primary key on a %s table "
                    "hotspots the trailing Range leaseholder; use a "
                    "UUID or hash-sharded key"
                    % (name, "range-partitioned" if partitioned else "high-write"),
                )
            )
    return findings


def lint_client(code):
    findings = []
    code = code or ""
    wraps_txn = bool(
        re.search(
            r"\b(BEGIN\b|transaction\s*\(|run_in_transaction|"
            r"execute_txn|with_transaction)",
            code,
            re.I,
        )
    )
    if not wraps_txn:
        return findings
    handles_40001 = bool(
        re.search(
            r"40001|serialization_failure|SerializationFailure|"
            r"restart_transaction|TransactionRetry",
            code,
        )
    )
    if not handles_40001:
        findings.append(
            _finding(
                "missing-40001-retry",
                "transaction wrapper never handles SQLSTATE 40001 "
                "(serialization_failure); retryable aborts will surface "
                "to callers",
            )
        )
        return findings
    bounded = bool(
        re.search(
            r"max_(?:retries|attempts)|retry_(?:limit|budget)|"
            r"attempts?\s*[<>]=?\s*\d|for\s+\w+\s+in\s+range\(\d+\)",
            code,
        )
    )
    if not bounded:
        findings.append(
            _finding(
                "unbounded-40001-retry",
                "40001 retry loop has no visible attempt bound; cap "
                "retries so a contended row cannot livelock the client",
            )
        )
    if not re.search(r"backoff|sleep|jitter", code, re.I):
        findings.append(
            _finding(
                "retry-without-backoff",
                "40001 retries without backoff/jitter thundering-herd "
                "the contended Range",
            )
        )
    return findings


def main():
    bad = (
        "CREATE TABLE events (id BIGSERIAL PRIMARY KEY, body TEXT) "
        "PARTITION BY RANGE (id);"
    )
    assert [f["rule"] for f in lint_schema(bad)] == ["monotonic-pk-hotspot"]
    good = "CREATE TABLE events (id UUID PRIMARY KEY, body TEXT);"
    assert lint_schema(good) == []
    client = (
        "for attempt in range(5):\n"
        "    try: run_in_transaction(fn)\n"
        "    except SerializationFailure: sleep(backoff(attempt))\n"
    )
    assert lint_client(client) == []
    print("distributed_sql_schema_lint: ok")


if __name__ == "__main__":
    main()
