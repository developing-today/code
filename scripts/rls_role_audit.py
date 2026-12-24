#!/usr/bin/env python3
"""RLS role/policy audit over the fleet migration corpus (#24838).

#24838 records that every application write path ran as ``service_role``
(BYPASSRLS) with no NOBYPASSRLS application role and zero CREATE POLICY
statements, so row-level security constrained nothing on the write paths.
The first slice (migration 0029) introduced ``fleet_runtime`` as a
NOLOGIN NOINHERIT NOBYPASSRLS PostgREST role, default-denied, with the
recorded decision that access is added only alongside an explicit
application boundary and policy — never an allow-all policy.

This audit is the regression gate for that contract. Scanning the SQL
corpus it fails when:

- a CREATE/ALTER ROLE (or USER) statement grants BYPASSRLS, SUPERUSER,
  or REPLICATION to any role;
- a statement defining ``fleet_runtime`` drops any of NOLOGIN,
  NOINHERIT, or NOBYPASSRLS;
- a CREATE POLICY is allow-all (``USING (true)`` / ``WITH CHECK
  (true)``), which the #24838 decision explicitly rejects;
- ``fleet_runtime`` receives table/schema grants before any policy
  exists for it (access must land with its policy, not before).

It enumerates (without failing) the remaining ``service_role`` grants
and the CREATE POLICY count, so the burn-down toward switching a
verified connection path to ``fleet_runtime`` stays visible.

Run bare from the repo root it audits ``pkgs/fleet/migrations/*.sql``;
with path arguments it audits those files. Comments and string
literals are stripped before parsing, so prose mentioning BYPASSRLS or
CREATE POLICY (as several migration headers do) never counts.
"""

import glob
import re
import sys

_ROLE_STMT = re.compile(
    r"\b(create|alter)\s+(role|user)\s+\"?([a-zA-Z_][\w$]*)\"?\b([^;]*)",
    re.IGNORECASE,
)
_POLICY_STMT = re.compile(
    r"\bcreate\s+policy\s+\"?([\w$]+)\"?\s+on\s+([\w$.]+)([^;]*)",
    re.IGNORECASE,
)
_GRANT_STMT = re.compile(r"\bgrant\s+([^;]*?)\s+to\s+([^;]+);", re.IGNORECASE)
_ALLOW_ALL = re.compile(
    r"\b(using|with\s+check)\s*\(\s*true\s*\)", re.IGNORECASE
)
_ELEVATED = ("bypassrls", "superuser", "replication")
_RUNTIME_REQUIRED = ("nologin", "noinherit", "nobypassrls")


def _strip_noise(sql):
    """Remove -- and /* */ comments and '...' string literals."""
    sql = re.sub(r"/\*.*?\*/", " ", sql, flags=re.DOTALL)
    sql = re.sub(r"--[^\n]*", " ", sql)
    sql = re.sub(r"'(?:[^']|'')*'", "''", sql)
    return sql


def _tokens(text):
    return set(re.findall(r"[a-z_]+", text.lower()))


def audit_sql(sql, source="<sql>"):
    """Audit one SQL text; return a findings dict."""
    clean = _strip_noise(sql)
    errors = []
    roles = {}
    for verb, _kind, name, attrs in _ROLE_STMT.findall(clean):
        name = name.lower()
        tokens = _tokens(attrs)
        roles.setdefault(name, set()).update(tokens)
        for elevated in _ELEVATED:
            if elevated in tokens:
                errors.append(
                    f"{source}: {verb.lower()} role {name} grants "
                    f"{elevated.upper()} (#24838: no new RLS-bypassing "
                    "application role)"
                )
        if name == "fleet_runtime":
            missing = [a for a in _RUNTIME_REQUIRED if a not in tokens]
            if missing:
                errors.append(
                    f"{source}: fleet_runtime statement missing "
                    + ", ".join(a.upper() for a in missing)
                    + " (#24838 default-deny contract)"
                )
    policies = []
    for policy_name, table, rest in _POLICY_STMT.findall(clean):
        policies.append((policy_name.lower(), table.lower()))
        if _ALLOW_ALL.search(rest):
            errors.append(
                f"{source}: policy {policy_name} on {table} is "
                "allow-all; #24838 decision rejects USING/WITH CHECK "
                "(true) policies"
            )
    service_role_grants = []
    runtime_grants = []
    runtime_membership = False
    for what, grantees in _GRANT_STMT.findall(clean):
        grantee_tokens = _tokens(grantees)
        what_clean = " ".join(what.split()).lower()
        if "service_role" in grantee_tokens:
            service_role_grants.append(what_clean)
        if what_clean == "fleet_runtime" and "authenticator" in grantee_tokens:
            runtime_membership = True
        elif "fleet_runtime" in grantee_tokens:
            runtime_grants.append(what_clean)
    if runtime_grants and not policies:
        errors.append(
            f"{source}: fleet_runtime receives grants "
            f"({'; '.join(runtime_grants)}) but no CREATE POLICY "
            "exists in this file; access must land with its policy "
            "(#24838)"
        )
    return {
        "source": source,
        "errors": errors,
        "roles": sorted(roles),
        "policies": policies,
        "service_role_grants": service_role_grants,
        "runtime_grants": runtime_grants,
        "runtime_membership": runtime_membership,
    }


def audit_paths(paths):
    """Audit files; aggregate findings. Corpus-level checks included."""
    findings = []
    for path in paths:
        with open(path, encoding="utf-8", errors="replace") as handle:
            findings.append(audit_sql(handle.read(), source=path))
    errors = [e for f in findings for e in f["errors"]]
    policies = [p for f in findings for p in f["policies"]]
    runtime_defined = any("fleet_runtime" in f["roles"] for f in findings)
    runtime_grants = [g for f in findings for g in f["runtime_grants"]]
    if runtime_grants and not policies:
        errors.append(
            "corpus: fleet_runtime has grants but the corpus defines "
            "zero CREATE POLICY statements (#24838)"
        )
    return {
        "files": len(findings),
        "errors": errors,
        "roles": sorted({r for f in findings for r in f["roles"]}),
        "policy_count": len(policies),
        "service_role_grant_count": sum(
            len(f["service_role_grants"]) for f in findings
        ),
        "runtime_defined": runtime_defined,
        "runtime_membership": any(
            f["runtime_membership"] for f in findings
        ),
    }


_SAMPLE_OK = """
-- header prose: service_role (BYPASSRLS), no CREATE POLICY yet
create role fleet_runtime nologin noinherit nobypassrls;
grant fleet_runtime to authenticator;
grant all on agent.lanes to service_role;
"""

_SAMPLE_BAD = """
create role app_writer login bypassrls;
alter role fleet_runtime login inherit;
create policy open_door on agent.lanes using (true);
grant select on agent.lanes to fleet_runtime;
"""


def _self_check():
    ok = audit_sql(_SAMPLE_OK, source="sample-ok")
    assert not ok["errors"], ok["errors"]
    assert ok["runtime_membership"]
    assert len(ok["service_role_grants"]) == 1
    bad = audit_sql(_SAMPLE_BAD, source="sample-bad")
    assert len(bad["errors"]) >= 4, bad["errors"]
    print("rls_role_audit self-check ok")


def main(argv):
    paths = argv[1:]
    if not paths:
        paths = sorted(glob.glob("pkgs/fleet/migrations/*.sql"))
    if not paths:
        _self_check()
        return 0
    report = audit_paths(paths)
    print(
        "rls_role_audit: {files} files, roles={roles}, "
        "policies={policy_count}, "
        "service_role_grants={service_role_grant_count}, "
        "fleet_runtime_defined={runtime_defined}, "
        "fleet_runtime_membership={runtime_membership}".format(**report)
    )
    for error in report["errors"]:
        print(f"ERROR: {error}", file=sys.stderr)
    if report["errors"]:
        return 1
    print("rls_role_audit ok (#24838 contract holds)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
