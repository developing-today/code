#!/usr/bin/env python3
"""Guard for the Atlas MCP query surface (#8625).

Queries run in the mcpx Atlas namespace under an explicit read scope,
are tenant-scoped and page-bounded, never return secret-bearing rows,
and every result carries provenance back to its source chunk.
"""

from __future__ import annotations

MAX_LIMIT = 100
REQUIRED_SCOPE = "atlas:read"


def check_query(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("namespace") != "atlas":
        findings.append("Atlas queries must run in the atlas mcpx namespace")
    if REQUIRED_SCOPE not in (record.get("caller_scopes") or ()):
        findings.append(f"caller lacks required scope {REQUIRED_SCOPE}")
    tenant = record.get("tenant")
    if not tenant:
        findings.append("query is not tenant-scoped")
    limit = record.get("limit")
    if not isinstance(limit, int) or not 1 <= limit <= MAX_LIMIT:
        findings.append(f"query limit must be within 1..{MAX_LIMIT}")
    if record.get("include_secret_rows"):
        findings.append("secret-bearing rows must never be queryable")
    for row in record.get("results") or ():
        if row.get("secret"):
            findings.append(f"result {row.get('id')} is secret-bearing")
        if tenant and row.get("tenant") != tenant:
            findings.append(f"result {row.get('id')} crosses tenant scope")
        if not row.get("provenance"):
            findings.append(f"result {row.get('id')} has no provenance")
    return findings


def _good() -> dict:
    return {
        "namespace": "atlas",
        "caller_scopes": ["atlas:read"],
        "tenant": "fleet",
        "limit": 20,
        "include_secret_rows": False,
        "results": [
            {"id": "c1", "tenant": "fleet", "secret": False, "provenance": "doc:1"}
        ],
    }


if __name__ == "__main__":
    assert check_query(_good()) == []
    print("atlas_mcp_query_authz_guard self-check OK")
