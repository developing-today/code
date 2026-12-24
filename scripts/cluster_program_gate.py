#!/usr/bin/env python3
"""Program gate for #1817: basement Talos/Cozystack cluster epic.

Encodes the epic's hard constraints as a checkable record: no HashiCorp
anything, everything bootstrappable and declarative from config in git
(no undocumented hand-built state), egress treated as the scarce
resource, and the cloud budget ceiling ($75/month is out; free tiers
preferred, $25-30 possible later). The first cluster is 3-5 nodes and
the suggested order starts with hardware inventory before bootstrap.
"""

from __future__ import annotations

HASHICORP = {
    "nomad",
    "consul",
    "vault",
    "terraform",
    "packer",
    "vagrant",
    "boundary",
    "waypoint",
}
DAY_ONE_SERVICES = {
    "postgres",
    "cloudflare-tunnel",
    "tailscale",
    "nats",
    "rustfs",
    "fluxcd",
    "drbd-linstor",
}
MAX_CLOUD_MONTHLY_USD = 30
NODE_RANGE = (3, 5)


def evaluate(plan):
    findings = []
    components = {str(c).strip().lower() for c in plan.get("components") or []}
    for component in sorted(components & HASHICORP):
        findings.append({"code": "cluster-hashicorp-component", "component": component})
    if not plan.get("declarative_config_in_git"):
        findings.append({"code": "cluster-not-declarative"})
    if plan.get("hand_built_state"):
        findings.append(
            {
                "code": "cluster-hand-built-state",
                "items": list(plan["hand_built_state"]),
            }
        )
    nodes = plan.get("node_count")
    if not isinstance(nodes, int) or not NODE_RANGE[0] <= nodes <= NODE_RANGE[1]:
        findings.append(
            {"code": "cluster-node-count-out-of-range", "node_count": nodes}
        )
    budget = plan.get("cloud_monthly_usd")
    if budget is None:
        findings.append({"code": "cluster-cloud-budget-undeclared"})
    elif budget > MAX_CLOUD_MONTHLY_USD:
        findings.append(
            {"code": "cluster-cloud-budget-over-ceiling", "cloud_monthly_usd": budget}
        )
    if not plan.get("egress_budget_declared"):
        # Egress is the scarce resource (one 2 Gbps fiber); a plan with no
        # egress budget has not engaged with the binding constraint.
        findings.append({"code": "cluster-no-egress-budget"})
    services = {str(s).strip().lower() for s in plan.get("day_one_services") or []}
    for service in sorted(DAY_ONE_SERVICES - services):
        findings.append({"code": "cluster-missing-day-one-service", "service": service})
    order = plan.get("build_order") or []
    if order and order[0] != "hardware-inventory":
        findings.append({"code": "cluster-inventory-not-first", "first": order[0]})
    if "talm-bootstrap" in order and "hardware-inventory" in order:
        if order.index("talm-bootstrap") < order.index("hardware-inventory"):
            findings.append({"code": "cluster-bootstrap-before-inventory"})
    return findings


def self_check():
    good = {
        "components": ["talos", "cozystack", "talm", "kubernetes"],
        "declarative_config_in_git": True,
        "hand_built_state": [],
        "node_count": 4,
        "cloud_monthly_usd": 10,
        "egress_budget_declared": True,
        "day_one_services": sorted(DAY_ONE_SERVICES),
        "build_order": [
            "hardware-inventory",
            "bmc-bios-audit",
            "talm-bootstrap",
            "storage-pools",
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    return True


if __name__ == "__main__":
    self_check()
    print("cluster_program_gate self-check OK")
