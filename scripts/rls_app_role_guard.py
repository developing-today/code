#!/usr/bin/env python3
"""Guard for #24838: NOBYPASSRLS application role invariants.

A role/policy census record must show: a dedicated application role exists
and is NOBYPASSRLS (not the table owner, not service_role); PERMISSIVE
policies exist for the application role on tenant-constrained tables (RLS
enabled with no policy for the app role = deny-all or bypass-only);
service_role use is confined to enumerated administrative paths — any
application read/write path running as service_role and not enumerated is
a finding; grants to the app role are least-privilege (never ALL).
"""

from __future__ import annotations


def check(record: dict) -> list[str]:
    findings: list[str] = []
    role = record.get("app_role") or {}
    if not role.get("name"):
        findings.append("no dedicated application role")
    else:
        if role["name"] in ("service_role", "anon", "authenticated"):
            findings.append(f"app role is a platform role: {role['name']}")
        if role.get("bypassrls"):
            findings.append("app role has BYPASSRLS")
        if role.get("is_table_owner"):
            findings.append("app role owns tables (owner bypasses RLS)")
    policies = record.get("policies") or {}
    for table in record.get("rls_enabled_tables", []):
        if not policies.get(table):
            findings.append(f"RLS-enabled table {table} has no app-role policy")
    enumerated = set(record.get("enumerated_admin_paths", []))
    for path in record.get("service_role_paths", []):
        if path not in enumerated:
            findings.append(
                f"application path runs as service_role, not enumerated: {path}"
            )
    for grant in record.get("app_role_grants", []):
        if grant.get("privilege") == "ALL":
            findings.append(
                f"app role granted ALL on {grant.get('object')} (not least-privilege)"
            )
    return findings


def _self_check() -> None:
    ok = {
        "app_role": {"name": "fleet_app", "bypassrls": False, "is_table_owner": False},
        "rls_enabled_tables": ["agent.tasks"],
        "policies": {"agent.tasks": ["fleet_app_tenant_rw"]},
        "service_role_paths": ["migrations"],
        "enumerated_admin_paths": ["migrations"],
        "app_role_grants": [{"object": "agent.tasks", "privilege": "SELECT"}],
    }
    assert check(ok) == [], check(ok)
    print("rls_app_role_guard self-check ok")


if __name__ == "__main__":
    _self_check()
