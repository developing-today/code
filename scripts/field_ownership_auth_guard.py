#!/usr/bin/env python3
"""#9429 AUTH-01 field ownership / scoped authorization — bounded guard slice (lane MC, 2026-12-24)."""


def validate(r):
    f = []
    if not r.get("principal_authenticated"):
        f.append("unauthenticated principal")
    if not r.get("capability"):
        f.append("missing capability")
    if r.get("scope") not in ("work", "ref", "field"):
        f.append("scope must be work/ref/field")
    if not r.get("field_owner"):
        f.append("field has no declared owner")
    if (
        r.get("field_owner")
        and r.get("writer") != r.get("field_owner")
        and not r.get("delegated")
    ):
        f.append("non-owner write without delegation")
    if r.get("expected_version") is None:
        f.append("missing expected version")
    if not r.get("reason"):
        f.append("missing reason")
    if r.get("visibility") not in ("private", "team", "public"):
        f.append("visibility undeclared")
    if not r.get("op_id"):
        f.append("missing op id")
    if r.get("wildcard_scope"):
        f.append("wildcard scope forbidden")
    return f


GOOD = dict(
    principal_authenticated=True,
    capability="field.write",
    scope="field",
    field_owner="pm",
    writer="pm",
    expected_version=3,
    reason="triage",
    visibility="team",
    op_id="op-1",
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
