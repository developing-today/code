#!/usr/bin/env python3
"""Cozystack install/upgrade readiness gate for the cluster (#1087).

Cozystack cannot be installed until the Talos bootstrap and cluster
interconnect exist; those live prerequisites stay on the issue.  This
pure policy core pins the online acceptance shape so the eventual
install is not improvised: exact version pin (never ``latest`` or a
range), talm preset path, committed config, healthy named nodes,
health checks with evidence, tunnel/Tailscale-only access, and a
written pin/upgrade policy with backup, staging, and rollback before
the first upgrade is needed.
"""

import copy
import re
import sys

VERSION_RE = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)$")
REQUIRED_HEALTH = ("api", "dashboard", "storage", "networking")


def _version(value):
    if not isinstance(value, str):
        return None
    match = VERSION_RE.match(value.strip())
    if not match:
        return None
    return tuple(int(part) for part in match.groups())


def _strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from _strings(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            yield from _strings(item)


def validate_cozystack_plan(plan, action="install"):
    """Return (True, []) only when install/upgrade may proceed."""
    if not isinstance(plan, dict):
        return False, ["Cozystack plan must be an object"]
    if action not in ("install", "upgrade"):
        return False, ["action must be install or upgrade"]
    findings = []
    if any("hashicorp" in text.lower() for text in _strings(plan)):
        findings.append("HashiCorp tooling is banned")
    if plan.get("talos_bootstrap_complete") is not True:
        findings.append("Talos bootstrap prerequisite is incomplete")
    if plan.get("interconnect_complete") is not True:
        findings.append("cluster interconnect prerequisite is incomplete")
    if plan.get("install_path") != "talm-preset":
        findings.append("install_path must be talm-preset")
    if plan.get("hand_built_state") is not False:
        findings.append("hand-built state is banned; bootstrap from config")
    if plan.get("config_committed") is not True:
        findings.append("Cozystack config must be committed")
    if not isinstance(plan.get("config_path"), str) or not plan["config_path"].strip():
        findings.append("config_path is required")

    target = _version(plan.get("version_pin"))
    if target is None:
        findings.append("version_pin must be an exact x.y.z version")

    nodes = plan.get("nodes")
    if not isinstance(nodes, list) or len(nodes) < 2:
        findings.append("at least two first nodes are required")
        nodes = []
    names = []
    for node in nodes:
        if not isinstance(node, dict):
            findings.append("every node must be an object")
            continue
        name = node.get("name")
        if not isinstance(name, str) or not name.strip():
            findings.append("every node needs a name")
        else:
            names.append(name)
        if node.get("healthy") is not True:
            findings.append(f"node {name}: health is not verified")
    if len(names) != len(set(names)):
        findings.append("node names must be unique")

    health = plan.get("health_checks")
    if not isinstance(health, dict):
        findings.append("health_checks are required")
    else:
        for check in REQUIRED_HEALTH:
            result = health.get(check)
            if (
                not isinstance(result, dict)
                or result.get("status") != "passed"
                or not str(result.get("evidence", "")).strip()
            ):
                findings.append(f"health check {check} must pass with evidence")

    access = plan.get("access") or {}
    if access.get("tailscale") is not True:
        findings.append("Tailscale access path must be documented")
    if access.get("cloudflare_tunnel") is not True:
        findings.append("Cloudflare tunnel access path must be documented")
    if access.get("public_dashboard") is not False:
        findings.append("dashboard must not be public")
    if access.get("api_auth_required") is not True:
        findings.append("API authentication must be required")

    policy = plan.get("upgrade_policy") or {}
    if policy.get("pin_policy_documented") is not True:
        findings.append("version-pin policy must be documented")
    if policy.get("backup_before_upgrade") is not True:
        findings.append("backup before upgrade is required")
    if policy.get("staged_rollout") is not True:
        findings.append("staged rollout is required")
    if not str(policy.get("rollback_plan", "")).strip():
        findings.append("rollback plan is required")
    if not str(policy.get("maintenance_window", "")).strip():
        findings.append("maintenance window is required")
    max_skew = policy.get("max_minor_skew")
    if max_skew not in (0, 1):
        findings.append("max_minor_skew must be 0 or 1")

    if action == "upgrade":
        current = _version(plan.get("current_version"))
        if current is None:
            findings.append("current_version must be an exact x.y.z version")
        elif target is not None:
            if target <= current:
                findings.append("upgrade target must be newer than current")
            if target[0] != current[0] or target[1] - current[1] > (max_skew or 0):
                findings.append("upgrade exceeds the pinned version skew")
    return not findings, findings


def example_plan():
    return {
        "talos_bootstrap_complete": True,
        "interconnect_complete": True,
        "install_path": "talm-preset",
        "hand_built_state": False,
        "config_committed": True,
        "config_path": "planning/cluster/cozystack.yaml",
        "version_pin": "1.6.4",
        "current_version": "1.6.3",
        "nodes": [
            {"name": "node-1", "healthy": True},
            {"name": "node-2", "healthy": True},
            {"name": "node-3", "healthy": True},
        ],
        "health_checks": {
            name: {"status": "passed", "evidence": f"{name} probe ok"}
            for name in REQUIRED_HEALTH
        },
        "access": {
            "tailscale": True,
            "cloudflare_tunnel": True,
            "public_dashboard": False,
            "api_auth_required": True,
        },
        "upgrade_policy": {
            "pin_policy_documented": True,
            "backup_before_upgrade": True,
            "staged_rollout": True,
            "rollback_plan": "restore prior pin and etcd snapshot",
            "maintenance_window": "Sunday 02:00 local",
            "max_minor_skew": 1,
        },
    }


def _self_check():
    plan = example_plan()
    assert validate_cozystack_plan(plan) == (True, [])
    assert validate_cozystack_plan(plan, "upgrade") == (True, [])
    broken = copy.deepcopy(plan)
    broken["version_pin"] = "latest"
    assert not validate_cozystack_plan(broken)[0]
    print("cluster_cozystack_readiness self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
