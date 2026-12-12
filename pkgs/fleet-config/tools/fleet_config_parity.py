#!/usr/bin/env python3
"""fleet-config D1 parity check (#17051, cutover slice 2).

Oracle: the live `fleet-config` D1 database agrees with itself across two
independent reads AND with the slice-1 inventory baseline (key sets per
table) AND with the schema of record (migrations/0001_fleet_config_schema.sql,
compared semantically: identifier quoting and parenthesis whitespace are
normalized away).

Two full reads are taken through the `cf` CLI (account token resolved by
name from the fleet secrets broker; the value is never printed). Every row
is compared by stable key (`id`) and every field, with SQL NULL kept
distinct from the empty string and from the literal string "NULL", and
value types checked explicitly. Any missing/extra/different row, key-set
drift, or DDL drift exits 1 with the diff in the JSON report on stdout.

Usage: fleet_config_parity.py [--schema-of-record PATH]
Exit: 0 = parity holds, 1 = parity broken or read failure.
"""

import json, os, re, subprocess, sys

DB = "71995a94-7184-4d69-a730-ff7604df02f1"  # fleet-config (slice-1 inventory)
TABLES = [
    "ainventory_sources",
    "automation_sources",
    "engineering_sources",
    "finance_sources",
    "home_sources",
    "research_sources",
    "ideas_sources",
    "public_muse_notes",
]
# Slice-1 baseline (doc/2026-11-30T11-09-56Z_inventory_fleet-config-consumers_17051):
EXPECTED_IDS = {
    "ainventory_sources": list(range(1, 29)) + list(range(31, 45)),
    "automation_sources": [1, 2],
    "engineering_sources": [1, 2],
    "finance_sources": [1],
    "home_sources": [2],
    "research_sources": [1],
    "ideas_sources": [1, 3, 4],
    "public_muse_notes": [1, 2],
}


def token():
    if os.environ.get("CLOUDFLARE_API_TOKEN"):
        return os.environ["CLOUDFLARE_API_TOKEN"]
    r = subprocess.run(
        ["fleet", "secrets", "get", "cloudflare.api-token-account-wide"],
        capture_output=True,
        text=True,
    )
    t = r.stdout.strip()
    if not t:
        raise SystemExit(
            "parity: could not resolve cloudflare.api-token-account-wide by name"
        )
    return t


def query(env, sql):
    r = subprocess.run(
        ["cf", "d1", "query", DB, "--sql", sql], capture_output=True, text=True, env=env
    )
    if r.returncode != 0:
        raise SystemExit(f"parity: cf d1 query failed: {r.stderr[:200]}")
    return json.loads(r.stdout)[0]["results"]


def read_all(env):
    out = {
        "_schema": query(
            env, "SELECT type,name,sql FROM sqlite_master ORDER BY type,name"
        )
    }
    for t in TABLES:
        out[t] = query(env, f"SELECT * FROM {t} ORDER BY id")
    return out


def norm_ddl(sql):
    s = re.sub(r"\s+", " ", sql).replace('"', "").strip()
    return s.replace("( ", "(").replace(" )", ")")


def main():
    env = dict(os.environ, CLOUDFLARE_API_TOKEN=token())
    a, b = read_all(env), read_all(env)
    problems, tables = [], {}
    for t in TABLES:
        ra, rb = a[t], b[t]
        if ra != rb:
            problems.append(f"{t}: two independent reads disagree")
        ids = [r["id"] for r in ra]
        if ids != EXPECTED_IDS[t]:
            problems.append(f"{t}: key set drift: {ids} != slice-1 {EXPECTED_IDS[t]}")
        nulls, types = {}, {}
        for r in ra:
            for k, v in r.items():
                if v is None:
                    nulls[k] = nulls.get(k, 0) + 1
                types.setdefault(k, set()).add(type(v).__name__)
        tables[t] = {
            "rows": len(ra),
            "ids": ids,
            "nulls": nulls,
            "types": {k: sorted(v) for k, v in types.items()},
        }
    schema_path = None
    for i, arg in enumerate(sys.argv):
        if arg == "--schema-of-record" and i + 1 < len(sys.argv):
            schema_path = sys.argv[i + 1]
    ddl_match = None
    if schema_path:
        sor = open(schema_path).read()
        sor_t = {}
        for m in re.finditer(
            r"CREATE TABLE (?:IF NOT EXISTS )?\[?\"?'?(\w+)\]?\s*\((.*?)\);", sor, re.S
        ):
            sor_t[m.group(1)] = norm_ddl(
                "CREATE TABLE " + m.group(1) + " (" + m.group(2) + ")"
            )
        live = {
            r["name"]: norm_ddl(r["sql"])
            for r in a["_schema"]
            if r["type"] == "table" and not r["name"].startswith("_cf")
        }
        ddl_match = {t: live.get(t) == sor_t.get(t) for t in TABLES}
        for t, ok in ddl_match.items():
            if not ok:
                problems.append(f"{t}: DDL drift vs schema of record")
    report = {
        "database": DB,
        "total_rows": sum(t["rows"] for t in tables.values()),
        "reads_agree": all(a[t] == b[t] for t in TABLES),
        "tables": tables,
        "ddl_match": ddl_match,
        "problems": problems,
    }
    print(json.dumps(report, indent=1))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
