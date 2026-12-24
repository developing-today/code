#!/usr/bin/env python3
"""Kubernetes RBAC baseline lint (#25564).

The lint catches two classes of manifest mistake that are easy to miss in
review:

* a ClusterRoleBinding granting a broad built-in role (cluster-admin,
  admin, or edit) at cluster scope, where a namespace-scoped RoleBinding
  is normally the least-privilege shape; and
* a ClusterRole that declares both ``aggregationRule`` and static
  ``rules``.  The aggregation controller owns the rules of an aggregated
  ClusterRole and overwrites static entries, so the combination does not
  mean what it appears to mean.

An explicit ``rbac.example.com/cluster-scope-justification`` annotation
can document a deliberate cluster-scoped admin/edit grant.  It does not
suppress a cluster-admin finding.
"""

from __future__ import annotations

import json
import sys

HIGH_PRIVILEGE_ROLES = {"cluster-admin", "admin", "edit"}
JUSTIFICATION_ANNOTATION = "rbac.example.com/cluster-scope-justification"


def _metadata(manifest):
    metadata = manifest.get("metadata") if isinstance(manifest, dict) else None
    return metadata if isinstance(metadata, dict) else {}


def _name(manifest):
    return _metadata(manifest).get("name") or "<unnamed>"


def validate_cluster_role(manifest):
    """Return findings for one ClusterRole manifest."""
    findings = []
    if not isinstance(manifest, dict) or manifest.get("kind") != "ClusterRole":
        return ["manifest kind must be 'ClusterRole'"]
    aggregation = manifest.get("aggregationRule")
    rules = manifest.get("rules")
    if aggregation is not None:
        if not isinstance(aggregation, dict):
            findings.append(
                "ClusterRole {!r} aggregationRule must be a mapping".format(
                    _name(manifest)
                )
            )
        elif rules:
            findings.append(
                "ClusterRole {!r} defines both aggregationRule and static "
                "rules; the aggregation controller overwrites static rules, "
                "so remove rules or aggregationRule".format(_name(manifest))
            )
    if rules is not None and not isinstance(rules, list):
        findings.append(
            "ClusterRole {!r} rules must be a list".format(_name(manifest))
        )
    return findings


def validate_binding(manifest):
    """Return findings for one RoleBinding or ClusterRoleBinding."""
    findings = []
    if not isinstance(manifest, dict):
        return ["binding manifest must be a mapping"]
    kind = manifest.get("kind")
    if kind not in {"RoleBinding", "ClusterRoleBinding"}:
        return ["binding kind must be 'RoleBinding' or 'ClusterRoleBinding'"]

    role_ref = manifest.get("roleRef")
    if not isinstance(role_ref, dict):
        return ["{} {!r} roleRef must be a mapping".format(kind, _name(manifest))]
    role_kind = role_ref.get("kind")
    role_name = role_ref.get("name")
    if kind == "ClusterRoleBinding" and role_kind != "ClusterRole":
        findings.append(
            "ClusterRoleBinding {!r} roleRef.kind is {!r}; it must reference "
            "a ClusterRole".format(_name(manifest), role_kind)
        )
    if role_kind not in {"Role", "ClusterRole"}:
        findings.append(
            "{} {!r} roleRef.kind {!r} is not Role or ClusterRole".format(
                kind, _name(manifest), role_kind
            )
        )

    if kind == "ClusterRoleBinding" and role_name in HIGH_PRIVILEGE_ROLES:
        annotations = _metadata(manifest).get("annotations") or {}
        justification = (
            annotations.get(JUSTIFICATION_ANNOTATION)
            if isinstance(annotations, dict)
            else None
        )
        if role_name == "cluster-admin" or not (
            isinstance(justification, str) and justification.strip()
        ):
            findings.append(
                "ClusterRoleBinding {!r} grants high-privilege ClusterRole "
                "{!r} cluster-wide; prefer a namespace-scoped RoleBinding "
                "unless cluster scope is deliberate and documented".format(
                    _name(manifest), role_name
                )
            )

    subjects = manifest.get("subjects") or []
    if not isinstance(subjects, list):
        findings.append(
            "{} {!r} subjects must be a list".format(kind, _name(manifest))
        )
        return findings
    binding_namespace = _metadata(manifest).get("namespace")
    for subject in subjects:
        if not isinstance(subject, dict) or subject.get("kind") != "ServiceAccount":
            continue
        subject_namespace = subject.get("namespace")
        if kind == "ClusterRoleBinding" and not subject_namespace:
            findings.append(
                "ClusterRoleBinding {!r} ServiceAccount subject {!r} must "
                "name its namespace".format(_name(manifest), subject.get("name"))
            )
        if (
            kind == "RoleBinding"
            and subject_namespace
            and binding_namespace
            and subject_namespace != binding_namespace
        ):
            findings.append(
                "RoleBinding {!r} ServiceAccount subject namespace {!r} "
                "does not match binding namespace {!r}".format(
                    _name(manifest), subject_namespace, binding_namespace
                )
            )
    return findings


def validate_manifests(manifests):
    """Validate an iterable of parsed RBAC manifests."""
    findings = []
    for manifest in manifests:
        if not isinstance(manifest, dict):
            findings.append("manifest must be a mapping")
        elif manifest.get("kind") == "ClusterRole":
            findings.extend(validate_cluster_role(manifest))
        elif manifest.get("kind") in {"RoleBinding", "ClusterRoleBinding"}:
            findings.extend(validate_binding(manifest))
    return findings


def _self_check():
    good = [
        {
            "kind": "ClusterRole",
            "metadata": {"name": "aggregated-view"},
            "aggregationRule": {"clusterRoleSelectors": [{"matchLabels": {"a": "b"}}]},
        },
        {
            "kind": "RoleBinding",
            "metadata": {"name": "edit-app", "namespace": "app"},
            "roleRef": {"kind": "ClusterRole", "name": "edit"},
            "subjects": [{"kind": "ServiceAccount", "name": "app"}],
        },
    ]
    bad = [
        {
            "kind": "ClusterRole",
            "metadata": {"name": "broken"},
            "aggregationRule": {"clusterRoleSelectors": []},
            "rules": [{"verbs": ["get"], "resources": ["pods"]}],
        },
        {
            "kind": "ClusterRoleBinding",
            "metadata": {"name": "too-broad"},
            "roleRef": {"kind": "ClusterRole", "name": "cluster-admin"},
            "subjects": [{"kind": "ServiceAccount", "name": "app"}],
        },
    ]
    assert validate_manifests(good) == []
    assert len(validate_manifests(bad)) == 3
    print("ok: RBAC baseline lint self-check passed")
    return 0


def main(argv):
    paths = [arg for arg in argv[1:] if not arg.startswith("--")]
    if not paths:
        return _self_check()
    if len(paths) != 1:
        print("usage: k8s_rbac_baseline_lint.py [MANIFESTS.json]")
        return 2
    with open(paths[0], encoding="utf-8") as handle:
        payload = json.load(handle)
    manifests = payload if isinstance(payload, list) else [payload]
    findings = validate_manifests(manifests)
    for finding in findings:
        print("ERROR: {}".format(finding))
    if not findings:
        print("ok: RBAC manifests pass baseline lint")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
