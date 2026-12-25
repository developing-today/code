#!/usr/bin/env python3
"""SSO relying-party integration guard (#9086, component H of #9078).

Hosted editions are relying parties for #9077 identity only; they
do not re-design identity. The same person across GitHub / Google
/ Microsoft / devtoday-OIDC doors is ONE tenancy account, roles
come from #1253's vocabulary (owner / orchestrator / agent /
read-only) with no parallel role system, each surface declares its
flow, the Drew-only gate relaxes without redesign, agent callers
use the scoped agent role, and gaps in #9077 are filed on #9077.
This guard names each violation of that contract.
"""

ROLES = {"owner", "orchestrator", "agent", "read-only"}
SURFACES = {"browser-dashboard", "service-to-service", "native-sync"}


def evaluate(snap):
    f = []
    if snap.get("redesigns_identity"):
        f.append("identity-redesigned-here")
    if snap.get("accounts_per_person") != 1:
        f.append("person-not-one-tenancy-account")
    if snap.get("parallel_role_system"):
        f.append("parallel-role-system")
    for role in snap.get("roles_used") or []:
        if role not in ROLES:
            f.append("role-outside-1253-vocabulary")
    flows = snap.get("surface_flows") or {}
    for surface in SURFACES:
        if not flows.get(surface):
            f.append("surface-flow-undeclared")
    if not snap.get("gate_relaxable_without_redesign"):
        f.append("gate-not-relaxable")
    if snap.get("agent_role") != "agent" or not snap.get("agent_scope_bounded"):
        f.append("agent-identity-unscoped")
    if snap.get("identity_gaps_filed_elsewhere"):
        f.append("gap-not-filed-on-9077")
    if snap.get("link_table_home") != "tenancy-db":
        f.append("link-table-home-wrong")
    return f


def _self_check():
    ok = {
        "redesigns_identity": False,
        "accounts_per_person": 1,
        "parallel_role_system": False,
        "roles_used": ["owner", "agent", "read-only"],
        "surface_flows": {
            "browser-dashboard": "auth-code-pkce",
            "service-to-service": "service-token",
            "native-sync": "device",
        },
        "gate_relaxable_without_redesign": True,
        "agent_role": "agent",
        "agent_scope_bounded": True,
        "identity_gaps_filed_elsewhere": False,
        "link_table_home": "tenancy-db",
    }
    assert evaluate(ok) == []
    assert "parallel-role-system" in evaluate(dict(ok, parallel_role_system=True))
    print("sso_relying_party_guard self-check OK")


if __name__ == "__main__":
    _self_check()
