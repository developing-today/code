#!/usr/bin/env python3
"""OTel k8sattributes DaemonSet lint (issue #26927).

A DaemonSet Collector running k8sattributesprocessor must either
scope its API watches to its own node
(``filter.node_from_env_var: KUBE_NODE_NAME`` with the env var wired
from ``spec.nodeName``) or run ``passthrough: true``; otherwise
every node watches every Pod cluster-wide. Extracting
``k8s.deployment.name`` additionally needs replicasets read RBAC.
This module lints one rendered deployment record and returns
stable finding codes; empty means the deployment is scoped.
"""
from __future__ import annotations

NODE_ENV_VAR = "KUBE_NODE_NAME"


def _rbac_allows(rules, resource, verbs):
    for rule in rules or []:
        resources = rule.get("resources") or []
        rule_verbs = rule.get("verbs") or []
        if resource in resources and all(v in rule_verbs for v in verbs):
            return True
    return False


def lint_k8sattributes_daemonset(record):
    """Return finding codes for one Collector deployment record.

    Expected keys: kind (str), processor (dict with optional
    filter_node_from_env_var, passthrough, extract_metadata list),
    env (dict name -> {field_ref}), rbac_rules (list of
    {resources, verbs}).
    """
    findings = []
    if record.get("kind") != "DaemonSet":
        # The node-scoping rule is specific to per-node DaemonSets;
        # a central Deployment has a different watch profile.
        return ["not-a-daemonset"]
    processor = record.get("processor") or {}
    passthrough = processor.get("passthrough") is True
    node_var = processor.get("filter_node_from_env_var")
    if not passthrough and not node_var:
        findings.append("unscoped-cluster-wide-watch")
    if node_var:
        if node_var != NODE_ENV_VAR:
            findings.append(f"unexpected-node-env-var:{node_var}")
        env = (record.get("env") or {}).get(node_var) or {}
        if env.get("field_ref") != "spec.nodeName":
            findings.append("node-env-var-not-from-spec-nodename")
    if passthrough and node_var:
        # Both set is contradictory: passthrough skips the API
        # association the node filter exists to scope.
        findings.append("passthrough-and-node-filter-both-set")
    extract = processor.get("extract_metadata") or []
    rules = record.get("rbac_rules")
    if not passthrough:
        if not _rbac_allows(rules, "pods", ["get", "list", "watch"]):
            findings.append("missing-pods-read-rbac")
        if "k8s.deployment.name" in extract and not _rbac_allows(
                rules, "replicasets", ["get", "list", "watch"]):
            findings.append("missing-replicasets-read-rbac")
        if "k8s.namespace.name" in extract and not _rbac_allows(
                rules, "namespaces", ["get", "list", "watch"]):
            findings.append("missing-namespaces-read-rbac")
    return sorted(findings)


def deployment_is_scoped(record):
    return lint_k8sattributes_daemonset(record) == []


def _good():
    return {
        "kind": "DaemonSet",
        "processor": {
            "filter_node_from_env_var": NODE_ENV_VAR,
            "passthrough": False,
            "extract_metadata": ["k8s.pod.name", "k8s.deployment.name"],
        },
        "env": {NODE_ENV_VAR: {"field_ref": "spec.nodeName"}},
        "rbac_rules": [
            {"resources": ["pods"], "verbs": ["get", "list", "watch"]},
            {"resources": ["replicasets"],
             "verbs": ["get", "list", "watch"]},
        ],
    }


def _self_check():
    assert lint_k8sattributes_daemonset(_good()) == []
    bad = _good()
    bad["processor"] = {"extract_metadata": ["k8s.deployment.name"]}
    bad["rbac_rules"] = []
    codes = lint_k8sattributes_daemonset(bad)
    assert "unscoped-cluster-wide-watch" in codes
    assert "missing-replicasets-read-rbac" in codes
    print("otel_k8sattributes_daemonset_lint self-check ok")


if __name__ == "__main__":
    _self_check()
