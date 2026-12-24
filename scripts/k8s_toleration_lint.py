#!/usr/bin/env python3
"""Kubernetes toleration manifest linter (#27321).

Rules over workload manifests (Pod, Deployment, StatefulSet,
DaemonSet, Job, CronJob; JSON form, as produced by
``kubectl get -o json`` or a kustomize/helm render piped through a
YAML-to-JSON step):

- Wildcard toleration: ``operator: Exists`` with no ``key`` tolerates
  every taint, including ``NoExecute`` node-problem taints. Flagged
  on non-system workloads (namespace outside kube-system /
  kube-public / kube-node-lease); system DaemonSets are the
  legitimate users.
- Stateful NoExecute: a StatefulSet tolerating a ``NoExecute`` taint
  must state ``tolerationSeconds`` explicitly -- absent means the pod
  is never evicted for that taint, which silently defeats node
  drains for stateful replicas; the value is a deliberate choice.
- ``tolerationSeconds`` on a non-NoExecute toleration is meaningless
  (the field only applies to NoExecute) and usually means the effect
  was edited without revisiting the seconds.

``lint_manifest(doc)`` is pure; the CLI scans JSON files (a single
object or a ``List``) and exits 1 on any finding.
"""
import json
import sys
from pathlib import Path

SYSTEM_NAMESPACES = {"kube-system", "kube-public", "kube-node-lease"}
WORKLOAD_KINDS = {"Pod", "Deployment", "StatefulSet", "DaemonSet",
                  "Job", "CronJob"}


def pod_spec(doc):
    kind = doc.get("kind")
    spec = doc.get("spec") or {}
    if kind == "Pod":
        return spec
    if kind == "CronJob":
        template = ((spec.get("jobTemplate") or {}).get("spec") or {})
        return ((template.get("template") or {}).get("spec") or {})
    return ((spec.get("template") or {}).get("spec") or {})


def is_wildcard(toleration):
    return (toleration.get("operator", "Equal") == "Exists"
            and not toleration.get("key"))


def lint_manifest(doc):
    findings = []
    kind = doc.get("kind")
    if kind not in WORKLOAD_KINDS:
        return findings
    meta = doc.get("metadata") or {}
    namespace = meta.get("namespace", "default")
    name = meta.get("name", "<unnamed>")
    tolerations = pod_spec(doc).get("tolerations") or []
    for tol in tolerations:
        effect = tol.get("effect")
        seconds = tol.get("tolerationSeconds")
        if is_wildcard(tol) and namespace not in SYSTEM_NAMESPACES:
            findings.append(
                "%s %s/%s: wildcard toleration (Exists, no key) on a "
                "non-system workload tolerates every taint (#27321)"
                % (kind, namespace, name))
        if (kind == "StatefulSet" and effect == "NoExecute"
                and seconds is None):
            findings.append(
                "%s %s/%s: NoExecute toleration without explicit "
                "tolerationSeconds; pod would never be evicted for "
                "this taint (#27321)" % (kind, namespace, name))
        if seconds is not None and effect != "NoExecute":
            findings.append(
                "%s %s/%s: tolerationSeconds set on effect %r; the "
                "field only applies to NoExecute (#27321)"
                % (kind, namespace, name, effect))
    return findings


def lint_document(doc):
    if doc.get("kind") == "List":
        findings = []
        for item in doc.get("items") or []:
            findings.extend(lint_manifest(item))
        return findings
    return lint_manifest(doc)


def main(argv):
    findings = []
    for arg in argv[1:]:
        for path in sorted(Path(arg).rglob("*.json")) \
                if Path(arg).is_dir() else [Path(arg)]:
            try:
                doc = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                continue
            findings.extend(
                "%s: %s" % (path, f) for f in lint_document(doc))
    for finding in findings:
        print(finding)
    print("count toleration_findings=%d" % len(findings))
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
